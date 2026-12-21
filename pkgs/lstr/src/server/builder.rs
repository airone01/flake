//! Builds every changed target of a job in a single `nix build --keep-going`.
//! Nix schedules the whole graph, across this machine and its remote
//! builders, and builds each derivation once even when several targets
//! need it, failures included.
//!
//! Nix's internal-json log is split per derivation. Each target's log then
//! gathers the derivations its closure needed, so a shared dependency's
//! output shows up in every target it affected, and a failure names the
//! derivation that broke.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead as _, BufReader, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context as _, Result};
use log::warn;
use serde_json::Value;

/// The whole build's output, next to the targets' logs
pub const BUILD_LOG: &str = "build.log";

// Nix's activity and result types, from libutil/logging.hh
const ACT_BUILD: u64 = 105;
const RES_BUILD_LOG_LINE: u64 = 101;
const RES_POST_BUILD_LOG_LINE: u64 = 107;
const LEVEL_ERROR: u64 = 0;
const LEVEL_INFO: u64 = 3;

/// A target to build.
pub struct Todo {
    /// Its index in the job's targets
    pub idx: usize,
    /// Its id, as in `Target::id`
    pub id: String,
    pub drv: String,
    pub log: PathBuf,
}

/// What happens to the targets, as it happens.
pub trait Report {
    /// One of the derivations the target needs started building.
    fn building(&mut self, todo: &Todo);
    /// The target is done: built, or why it failed.
    fn done(&mut self, todo: &Todo, result: Result<(), String>);
}

/// One line of `--log-format internal-json`.
#[derive(Debug, PartialEq)]
enum Event {
    Build {
        id: u64,
        drv: String,
        machine: String,
    },
    Line {
        id: u64,
        line: String,
    },
    Stop {
        id: u64,
    },
    Msg {
        level: u64,
        text: String,
    },
    /// Any other line, like other activities, or plain stderr
    Other(String),
}

fn parse_line(line: &str) -> Event {
    let Some(v) = line
        .strip_prefix("@nix ")
        .and_then(|json| serde_json::from_str::<Value>(json).ok())
    else {
        return Event::Other(line.to_string());
    };
    let id = v["id"].as_u64().unwrap_or_default();
    let ty = v["type"].as_u64();
    let field = |i: usize| v["fields"][i].as_str().map(String::from);
    match v["action"].as_str() {
        Some("start") if ty == Some(ACT_BUILD) => match field(0) {
            Some(drv) => Event::Build {
                id,
                drv,
                machine: field(1).unwrap_or_default(),
            },
            None => Event::Other(line.to_string()),
        },
        Some("result") if matches!(ty, Some(RES_BUILD_LOG_LINE | RES_POST_BUILD_LOG_LINE)) => {
            Event::Line {
                id,
                line: field(0).unwrap_or_default(),
            }
        }
        Some("stop") => Event::Stop { id },
        Some("msg") => Event::Msg {
            level: v["level"].as_u64().unwrap_or(LEVEL_INFO),
            text: strip_ansi(v["msg"].as_str().unwrap_or_default()),
        },
        _ => Event::Other(line.to_string()),
    }
}

/// Removes terminal colours from Nix's messages.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        if chars.next() == Some('[') {
            // up to the final byte of the sequence
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    out
}

/// The `.drv` paths a message mentions.
fn mentioned_drvs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("/nix/store/") {
        let path: String = rest[start..]
            .chars()
            .take_while(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | '`' | ','))
            .collect();
        rest = &rest[start + path.len()..];
        if path.ends_with(".drv") {
            out.push(path);
        }
    }
    out
}

/// `/nix/store/<hash>-lstr-0.5.0.drv` → `lstr-0.5.0`
fn drv_name(drv: &str) -> &str {
    let base = drv.rsplit('/').next().unwrap_or(drv);
    let base = base.strip_suffix(".drv").unwrap_or(base);
    base.split_once('-').map_or(base, |(_, name)| name)
}

/// The log file of a derivation, in the job's `drvs` directory.
fn drv_log_name(drv: &str) -> String {
    format!("{}.log", drv.rsplit('/').next().unwrap_or(drv))
}

fn nix_store(args: &[&str]) -> Result<Vec<String>> {
    let out = Command::new("nix-store")
        .args(args)
        .stderr(Stdio::null())
        .output()
        .context("Failed to run `nix-store`")?;
    anyhow::ensure!(
        out.status.success(),
        "`nix-store {}` failed",
        args.join(" ")
    );
    Ok(String::from_utf8(out.stdout)?
        .lines()
        .map(String::from)
        .collect())
}

/// Every derivation `drv` depends on, itself included.
fn closure(drv: &str) -> HashSet<String> {
    match nix_store(&["--query", "--requisites", drv]) {
        Ok(paths) => paths.into_iter().filter(|p| p.ends_with(".drv")).collect(),
        Err(err) => {
            warn!("Failed to list the dependencies of {drv}: {err:#}");
            HashSet::from([drv.to_string()])
        }
    }
}

/// Whether every output of `drv` is in the store.
fn built(drv: &str) -> bool {
    let Ok(outputs) = nix_store(&["--query", "--outputs", drv]) else {
        return false;
    };
    Command::new("nix-store")
        .arg("--check-validity")
        .args(&outputs)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The state of the build, from Nix's log.
struct Build<'a> {
    todo: &'a [Todo],
    closures: Vec<HashSet<String>>,
    drv_dir: PathBuf,
    build_log: File,
    /// Activity id → derivation
    activities: HashMap<u64, String>,
    /// Derivations that started building, in that order
    started: Vec<String>,
    machines: HashMap<String, String>,
    errors: Vec<String>,
    building: Vec<bool>,
    settled: Vec<bool>,
}

impl Build<'_> {
    fn event(&mut self, event: Event, report: &mut impl Report) {
        match event {
            Event::Build { id, drv, machine } => {
                self.activities.insert(id, drv.clone());
                if !machine.is_empty() {
                    self.machines.insert(drv.clone(), machine);
                }
                if self.started.contains(&drv) {
                    return;
                }
                let _ = writeln!(self.build_log, "building '{drv}'");
                // Create (truncate) the log now so a derivation that emits no
                // lines still gets an empty log. Each line then reopens it in
                // append mode, so only one derivation log is ever open at once
                // (a large build can touch thousands of them).
                if let Err(err) = File::create(self.drv_dir.join(drv_log_name(&drv))) {
                    warn!("Failed to create the log of {drv}: {err}");
                }
                self.started.push(drv.clone());
                for (i, t) in self.todo.iter().enumerate() {
                    if !self.building[i] && !self.settled[i] && self.closures[i].contains(&drv) {
                        self.building[i] = true;
                        report.building(t);
                    }
                }
            }
            Event::Line { id, line } => {
                if let Some(drv) = self.activities.get(&id) {
                    match OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(self.drv_dir.join(drv_log_name(drv)))
                    {
                        Ok(mut log) => {
                            let _ = writeln!(log, "{line}");
                        }
                        Err(err) => warn!("Failed to append to the log of {drv}: {err}"),
                    }
                }
            }
            Event::Stop { id } => {
                let Some(drv) = self.activities.remove(&id) else {
                    return;
                };
                // A remote build has two activities: wait for its outputs
                let tops: Vec<_> = (0..self.todo.len())
                    .filter(|&i| !self.settled[i] && self.todo[i].drv == drv)
                    .collect();
                if !tops.is_empty() && built(&drv) {
                    for i in tops {
                        self.settle(i, true, report);
                    }
                }
            }
            Event::Msg { level, text } => {
                if level <= LEVEL_INFO {
                    let _ = writeln!(self.build_log, "{text}");
                }
                if level == LEVEL_ERROR {
                    self.errors.push(text);
                }
            }
            Event::Other(line) => {
                let _ = writeln!(self.build_log, "{line}");
            }
        }
    }

    /// Derivations that started building and that an error names.
    fn failed(&self) -> HashSet<&str> {
        let started: HashSet<&str> = self.started.iter().map(String::as_str).collect();
        self.errors
            .iter()
            .flat_map(|e| mentioned_drvs(e))
            .filter_map(|d| started.get(d.as_str()).copied())
            .collect()
    }

    /// Other targets of this build that need `drv`.
    fn sharing(&self, i: usize, drv: &str) -> Vec<&str> {
        (0..self.todo.len())
            .filter(|&j| j != i && self.closures[j].contains(drv))
            .map(|j| self.todo[j].id.as_str())
            .collect()
    }

    fn settle(&mut self, i: usize, ok: bool, report: &mut impl Report) {
        self.settled[i] = true;
        let t = &self.todo[i];
        let failed = self.failed();
        let roots: Vec<&str> = self
            .started
            .iter()
            .map(String::as_str)
            .filter(|d| failed.contains(d) && self.closures[i].contains(*d))
            .collect();
        let result = if ok {
            Ok(())
        } else {
            Err(failure(&t.drv, &roots, |d| self.sharing(i, d).len()))
        };

        if let Err(err) = self.write_log(i, &result, &failed) {
            warn!("Failed to write the log of {}: {err:#}", t.id);
        }
        report.done(t, result);
    }

    fn write_log(
        &self,
        i: usize,
        result: &Result<(), String>,
        failed: &HashSet<&str>,
    ) -> Result<()> {
        let t = &self.todo[i];
        let mut log = File::create(&t.log)?;
        writeln!(
            log,
            "$ nix build --no-link --keep-going <every changed target>"
        )?;
        writeln!(
            log,
            "One build for the whole job: its full output is in {BUILD_LOG}."
        )?;
        writeln!(log, "Target: {}", t.drv)?;
        match result {
            Ok(()) => writeln!(log, "Result: built")?,
            Err(err) => writeln!(log, "Result: {err}")?,
        }

        let mine: Vec<&String> = self
            .started
            .iter()
            .filter(|d| self.closures[i].contains(*d))
            .collect();
        if mine.is_empty() && result.is_ok() {
            writeln!(
                log,
                "Nothing to build: every output was already in the store."
            )?;
        } else {
            writeln!(log, "\nDerivations built for this target:")?;
        }
        for drv in &mine {
            let mut line = format!("  {drv}");
            if let Some(m) = self.machines.get(*drv) {
                line += &format!(" on {m}");
            }
            if failed.contains(drv.as_str()) {
                line += " (failed)";
            }
            let others = self.sharing(i, drv);
            if !others.is_empty() {
                line += &format!(", also for {}", others.join(", "));
            }
            writeln!(log, "{line}")?;
        }

        for drv in &mine {
            writeln!(log, "\n=== {drv} ===")?;
            match fs::read(self.drv_dir.join(drv_log_name(drv))) {
                Ok(bytes) => log.write_all(&bytes)?,
                Err(err) => writeln!(log, "(no log: {err})")?,
            }
        }

        let errors: Vec<&String> = self
            .errors
            .iter()
            .filter(|e| {
                mentioned_drvs(e)
                    .iter()
                    .any(|d| self.closures[i].contains(d))
            })
            .collect();
        if !errors.is_empty() {
            writeln!(log, "\n=== Errors ===")?;
            for e in errors {
                writeln!(log, "{e}")?;
            }
        }
        Ok(())
    }
}

/// Why a target failed, for its commit status.
fn failure(target: &str, roots: &[&str], sharing: impl Fn(&str) -> usize) -> String {
    if roots.is_empty() || roots.contains(&target) {
        return "Build failed".to_string();
    }
    let names: Vec<&str> = roots.iter().map(|d| drv_name(d)).collect();
    let mut out = match names.as_slice() {
        [one] => format!("Dependency {one} failed"),
        many => format!("{} dependencies failed: {}", many.len(), many.join(", ")),
    };
    let others = roots.iter().map(|d| sharing(d)).max().unwrap_or(0);
    if others > 0 {
        let s = if others == 1 { "" } else { "s" };
        out += &format!(" (also breaks {others} other target{s})");
    }
    out
}

/// Builds the targets, reporting each one as it starts and finishes.
/// Fails only when Nix can't run at all; every target is reported otherwise.
pub fn build(job_dir: &Path, todo: &[Todo], report: &mut impl Report) -> Result<()> {
    let drv_dir = job_dir.join("drvs");
    fs::create_dir_all(&drv_dir)
        .with_context(|| format!("Failed to create '{}'", drv_dir.display()))?;
    let mut build_log = File::create(job_dir.join(BUILD_LOG))?;
    for t in todo {
        let note = format!(
            "Building: this log is written when the target finishes.\n\
             The job's {BUILD_LOG} shows the build as it happens.\n"
        );
        if let Err(err) = fs::write(&t.log, note) {
            warn!("Failed to create the log of {}: {err}", t.id);
        }
    }

    let mut b = Build {
        todo,
        closures: todo.iter().map(|t| closure(&t.drv)).collect(),
        drv_dir,
        build_log: build_log.try_clone()?,
        activities: HashMap::new(),
        started: Vec::new(),
        machines: HashMap::new(),
        errors: Vec::new(),
        building: vec![false; todo.len()],
        settled: vec![false; todo.len()],
    };

    // Targets that are already in the store are done
    for (i, t) in todo.iter().enumerate() {
        if built(&t.drv) {
            b.settle(i, true, report);
        }
    }

    let mut installables: Vec<String> = Vec::new();
    for (i, t) in todo.iter().enumerate() {
        let installable = format!("{}^*", t.drv);
        if !b.settled[i] && !installables.contains(&installable) {
            installables.push(installable);
        }
    }
    if installables.is_empty() {
        writeln!(
            build_log,
            "Nothing to build: every output was already in the store."
        )?;
        return Ok(());
    }

    let args = [
        "build",
        "--no-link",
        "--keep-going",
        "--log-format",
        "internal-json",
    ];
    writeln!(
        build_log,
        "$ nix {} {}",
        args.join(" "),
        installables.join(" ")
    )?;
    let mut child = Command::new("nix")
        .args(args)
        .args(&installables)
        .stdout(Stdio::from(build_log.try_clone()?))
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to run `nix build`")?;

    let stderr = child.stderr.take().expect("stderr is piped");
    for line in BufReader::new(stderr).lines() {
        match line {
            Ok(line) => b.event(parse_line(&line), report),
            Err(err) => {
                warn!("Failed to read `nix build`'s output: {err}");
                break;
            }
        }
    }
    let status = child.wait().context("Failed to wait for `nix build`")?;
    writeln!(build_log, "nix build: {status}")?;

    for (i, t) in todo.iter().enumerate() {
        if !b.settled[i] {
            let ok = built(&t.drv);
            b.settle(i, ok, report);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_internal_json() {
        assert_eq!(
            parse_line(
                r#"@nix {"action":"start","fields":["/nix/store/x-ok.drv","ssh-ng://b",1,1],"id":7,"level":3,"parent":1,"text":"building","type":105}"#
            ),
            Event::Build {
                id: 7,
                drv: "/nix/store/x-ok.drv".into(),
                machine: "ssh-ng://b".into()
            }
        );
        assert_eq!(
            parse_line(r#"@nix {"action":"result","fields":["hello"],"id":7,"type":101}"#),
            Event::Line {
                id: 7,
                line: "hello".into()
            }
        );
        assert_eq!(
            parse_line(r#"@nix {"action":"stop","id":7}"#),
            Event::Stop { id: 7 }
        );
        assert_eq!(
            parse_line(
                r#"@nix {"action":"msg","level":0,"msg":"\u001b[31;1merror:\u001b[0m builder for '\u001b[35;1m/nix/store/x-bad.drv\u001b[0m' failed"}"#
            ),
            Event::Msg {
                level: 0,
                text: "error: builder for '/nix/store/x-bad.drv' failed".into()
            }
        );
        // progress results and plain stderr
        assert!(matches!(
            parse_line(r#"@nix {"action":"result","fields":[0,0,0,0],"id":7,"type":105}"#),
            Event::Other(_)
        ));
        assert_eq!(parse_line("warning: x"), Event::Other("warning: x".into()));
    }

    #[test]
    fn finds_drvs_in_messages() {
        assert_eq!(
            mentioned_drvs(
                "error: 1 dependencies of derivation '/nix/store/a-x.drv' failed to build; see /nix/store/b-y.drv, /nix/store/c-out"
            ),
            ["/nix/store/a-x.drv", "/nix/store/b-y.drv"]
        );
        assert_eq!(
            drv_name("/nix/store/abc-lstr-0.5.0-vendor.drv"),
            "lstr-0.5.0-vendor"
        );
    }

    #[test]
    fn describes_failures() {
        let none = |_: &str| 0;
        assert_eq!(failure("/t.drv", &[], none), "Build failed");
        assert_eq!(failure("/t.drv", &["/t.drv"], none), "Build failed");
        assert_eq!(
            failure("/t.drv", &["/nix/store/h-vendor.drv"], |_| 1),
            "Dependency vendor failed (also breaks 1 other target)"
        );
        assert_eq!(
            failure(
                "/t.drv",
                &["/nix/store/h-a.drv", "/nix/store/h-b.drv"],
                none
            ),
            "2 dependencies failed: a, b"
        );
    }

    /// The log of a failed shared dependency reaches every target needing it.
    #[test]
    fn splits_logs_per_target() {
        let dir = tempdir::TempDir::new("lstr-build").unwrap();
        let todo: Vec<Todo> = ["a", "b"]
            .iter()
            .enumerate()
            .map(|(idx, n)| Todo {
                idx,
                id: format!("packages/x/{n}"),
                drv: format!("/nix/store/h-{n}.drv"),
                log: dir.path().join(format!("{n}.log")),
            })
            .collect();
        let shared = "/nix/store/h-dep.drv";
        let set = |ds: &[&str]| ds.iter().map(|d| d.to_string()).collect::<HashSet<_>>();
        fs::create_dir_all(dir.path().join("drvs")).unwrap();
        let mut b = Build {
            todo: &todo,
            closures: vec![
                set(&["/nix/store/h-a.drv", shared]),
                set(&["/nix/store/h-b.drv", shared]),
            ],
            drv_dir: dir.path().join("drvs"),
            build_log: File::create(dir.path().join(BUILD_LOG)).unwrap(),
            activities: HashMap::new(),
            started: Vec::new(),
            machines: HashMap::new(),
            errors: Vec::new(),
            building: vec![false; 2],
            settled: vec![false; 2],
        };

        #[derive(Default)]
        struct Seen(Vec<String>);
        impl Report for Seen {
            fn building(&mut self, t: &Todo) {
                self.0.push(format!("building {}", t.id));
            }
            fn done(&mut self, t: &Todo, r: Result<(), String>) {
                self.0.push(format!("{}: {r:?}", t.id));
            }
        }
        let mut seen = Seen::default();

        for line in [
            r#"@nix {"action":"start","fields":["/nix/store/h-dep.drv","",1,1],"id":1,"type":105}"#,
            r#"@nix {"action":"result","fields":["compiling dep"],"id":1,"type":101}"#,
            r#"@nix {"action":"msg","level":0,"msg":"error: hash mismatch in fixed-output derivation '/nix/store/h-dep.drv'"}"#,
            r#"@nix {"action":"stop","id":1}"#,
            r#"@nix {"action":"msg","level":0,"msg":"error: 1 dependencies of derivation '/nix/store/h-a.drv' failed to build"}"#,
        ] {
            b.event(parse_line(line), &mut seen);
        }
        b.settle(0, false, &mut seen);
        b.settle(1, false, &mut seen);

        assert_eq!(
            seen.0,
            [
                "building packages/x/a",
                "building packages/x/b",
                r#"packages/x/a: Err("Dependency dep failed (also breaks 1 other target)")"#,
                r#"packages/x/b: Err("Dependency dep failed (also breaks 1 other target)")"#,
            ]
        );
        let a = fs::read_to_string(&todo[0].log).unwrap();
        assert!(
            a.contains("/nix/store/h-dep.drv (failed), also for packages/x/b"),
            "{a}"
        );
        assert!(a.contains("compiling dep"), "{a}");
        assert!(a.contains("hash mismatch"), "{a}");
        assert!(
            a.contains("1 dependencies of derivation '/nix/store/h-a.drv'"),
            "{a}"
        );
        let b_log = fs::read_to_string(&todo[1].log).unwrap();
        assert!(b_log.contains("compiling dep"), "{b_log}");
        // a's own error isn't b's
        assert!(!b_log.contains("h-a.drv' failed"), "{b_log}");
    }
}
