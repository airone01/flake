//! `lstr serve`: the LSTR website. People sign in with GitHub and add their
//! repositories by installing the LSTR GitHub App on them; once an admin
//! approves a repository, its webhooks start jobs that run
//! list → changed → build locally and report commit statuses.

mod auth;
mod builder;
mod db;
mod github;
mod html;
mod pipeline;
mod queue;
mod web;
mod webhook;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

use anyhow::{Context as _, Result};
use log::{info, warn};

pub use self::github::{App, Urls};
use self::{auth::OAuth, db::Db, github::GitHub, queue::Queue};

pub struct Config {
    pub listen: String,
    pub state_dir: PathBuf,
    /// The GitHub App's webhook secret
    pub secret: Vec<u8>,
    /// No app means dry-run: statuses are only logged
    pub app: Option<App>,
    /// GitHub logins of the admins, who approve repositories
    pub admins: Vec<String>,
    /// Globs of branch names to skip
    pub skip_branches: Vec<String>,
    pub urls: Urls,
    pub jobs: usize,
    pub public_url: Option<String>,
    /// GitHub OAuth app; without it, nobody can sign in
    pub oauth: Option<(String, String)>,
}

pub fn read_secret(path: &Path) -> Result<String> {
    Ok(fs::read_to_string(path)
        .with_context(|| format!("Failed to read '{}'", path.display()))?
        .trim()
        .to_string())
}

impl Config {
    pub fn is_admin(&self, login: &str) -> bool {
        self.admins.iter().any(|a| a.eq_ignore_ascii_case(login))
    }

    /// Whether a branch matches any `--skip-branch` glob. Only ever called with
    /// the repository's own branches, never a fork's.
    pub fn skip_branch(&self, branch: &str) -> bool {
        self.skip_branches.iter().any(|p| glob_match(p, branch))
    }
}

/// Matches a shell-style glob against `text`. `*` stands for any run of
/// characters including none, `?` for exactly one; every other character is
/// literal. There are no character classes, and `/` is ordinary, so `*` spans
/// path separators (branch names may contain `/`).
fn glob_match(pattern: &str, text: &str) -> bool {
    let (pat, txt): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t) = (0, 0);
    // Where to resume if a tentative `*` match has to grow by one character.
    let (mut star, mut matched) = (None, 0);
    while t < txt.len() {
        if p < pat.len() && (pat[p] == '?' || pat[p] == txt[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star = Some(p);
            matched = t;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            matched += 1;
            t = matched;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

/// Catches up with installations GitHub knows of but LSTR missed, e.g.
/// made while it was down. Returns how many repositories were seen.
pub fn sync_installations(cfg: &Config, github: &GitHub, db: &Db) -> Result<usize> {
    let installations = github.installations()?;
    let t = queue::now() as i64;
    let mut seen = 0;
    let known = db.installation_ids()?;
    for id in known {
        if !installations.iter().any(|(i, _)| i.id == id) {
            info!("Installation {id} is gone");
            db.delete_installation(id)?;
        }
    }
    for (inst, repos) in &installations {
        db.upsert_installation(inst.id, &inst.account.login, t)?;
        // Who installed it isn't listed: for a user, it's them
        let owner = (inst.account.kind == "User").then_some(inst.account.id);
        for repo in repos {
            let approve = owner.is_some() && cfg.is_admin(&inst.account.login);
            db.add_repo(repo, inst.id, owner, approve, t)?;
            seen += 1;
        }
    }
    Ok(seen)
}

pub fn serve(cfg: Config) -> Result<()> {
    fs::create_dir_all(&cfg.state_dir)
        .with_context(|| format!("Failed to create '{}'", cfg.state_dir.display()))?;

    let db = Arc::new(Db::open(&cfg.state_dir.join("lstr.db"))?);
    if let Ok(n) = db.purge_expired_sessions(queue::now() as i64)
        && n > 0
    {
        info!("Removed {n} expired sessions");
    }
    let oauth = match (&cfg.oauth, &cfg.public_url) {
        (Some((id, secret)), Some(url)) => Some(Arc::new(OAuth::new(
            id.clone(),
            secret.clone(),
            url,
            cfg.urls.clone(),
        ))),
        (Some(_), None) => {
            warn!("GitHub sign-in needs --public-url for its callback: disabled");
            None
        }
        (None, _) => {
            warn!("No GitHub OAuth app: signing in is disabled");
            None
        }
    };

    let mut cfg = cfg;
    let github = Arc::new(GitHub::new(cfg.app.take(), cfg.urls.clone()));
    if !github.enabled() {
        warn!("No GitHub App: statuses will only be logged");
    }
    let cfg = Arc::new(cfg);
    let queue = Queue::new(cfg.state_dir.clone());
    // Before the workers start, so the retries' statuses come after these
    pipeline::recover(&queue, &github, &db);
    let fetch_lock = Arc::new(Mutex::new(()));

    if github.enabled() {
        let (cfg, github, db) = (cfg.clone(), github.clone(), db.clone());
        thread::spawn(move || match sync_installations(&cfg, &github, &db) {
            Ok(n) => info!("Synced installations: {n} repositories"),
            Err(err) => warn!("Failed to sync installations: {err:#}"),
        });
    }

    for n in 0..cfg.jobs.max(1) {
        let (cfg, queue, github, db, fetch_lock) = (
            cfg.clone(),
            queue.clone(),
            github.clone(),
            db.clone(),
            fetch_lock.clone(),
        );
        thread::Builder::new()
            .name(format!("worker-{n}"))
            .spawn(move || {
                let ctx = pipeline::Ctx {
                    cfg: &cfg,
                    queue: &queue,
                    github: &github,
                    db: &db,
                    fetch_lock: &fetch_lock,
                };
                loop {
                    let job = queue.take();
                    info!(
                        "Job {} started: {} {:.8}..{:.8}",
                        job.id, job.repo, job.base, job.head
                    );
                    pipeline::run(&ctx, &job);
                }
            })?;
    }

    // Builds run on the worker threads above; tokio only serves the website
    let state = web::AppState {
        cfg: cfg.clone(),
        queue,
        db,
        github,
        oauth,
    };
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = tokio::net::TcpListener::bind(&cfg.listen)
                .await
                .with_context(|| format!("Failed to listen on {}", cfg.listen))?;
            info!("Listening on {}", cfg.listen);
            axum::serve(listener, web::router(state))
                .with_graceful_shutdown(shutdown())
                .await
                .context("Web server failed")
        })
}

/// Resolves on Ctrl-C or SIGTERM (systemd stopping the service).
async fn shutdown() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("failed to listen for SIGTERM");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    info!("Shutting down");
}

/// Maps `/jobs/<id>/<name>.log` to a file, refusing anything else.
fn log_path(queue: &Queue, path: &str) -> Option<PathBuf> {
    let rest = path.strip_prefix("/jobs/")?;
    let (id, name) = rest.split_once('/')?;
    let id: u64 = id.parse().ok()?;
    let safe = name.ends_with(".log")
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    safe.then(|| queue.job_dir(id).join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match(
            "release-please--branches--*",
            "release-please--branches--main"
        ));
        assert!(glob_match(
            "release-please--branches--*",
            "release-please--branches--feature/x"
        ));
        assert!(!glob_match("release-please--branches--*", "release-please"));
        assert!(!glob_match(
            "release-please--branches--*",
            "feature/release-please--branches--x"
        ));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("main", "main"));
        assert!(!glob_match("main", "mainline"));
        assert!(glob_match("v?.?", "v1.2"));
        assert!(!glob_match("v?.?", "v1.23"));
        assert!(glob_match("a*b*c", "axxbyyc"));
        assert!(!glob_match("a*b*c", "axxbyy"));
        assert!(glob_match("", ""));
        assert!(!glob_match("", "x"));
    }

    #[test]
    fn log_paths() {
        let dir = tempdir::TempDir::new("lstr-test").unwrap();
        let q = Queue::new(dir.path().to_path_buf());
        assert_eq!(
            log_path(&q, "/jobs/12/packages_lstr.log"),
            Some(dir.path().join("jobs/12/packages_lstr.log"))
        );
        assert_eq!(log_path(&q, "/jobs/12/../../etc/passwd"), None);
        assert_eq!(log_path(&q, "/jobs/12/..log"), None);
        assert_eq!(log_path(&q, "/jobs/x/a.log"), None);
        assert_eq!(log_path(&q, "/jobs/12/job.json"), None);
    }
}
