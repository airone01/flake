use std::{fs::File, io::Write as _, path::Path, sync::Mutex, thread};

use anyhow::{Context as _, Result, anyhow, bail};
use log::{error, info, warn};

use super::{
    Config,
    db::{Db, Repo, RepoState},
    github::{GitHub, State, Statuses},
    queue::{Job, JobState, Queue, TargetState, TargetStatus},
};
use crate::{
    build::build_drv,
    drvs::{Drvs, eval_drvs},
    git::{MIRROR_REFSPECS, fetch, resolve},
    targets::Target,
};

/// Status context that sums up a whole job. Make this one required on main.
pub const AGGREGATE: &str = "LSTR";

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub queue: &'a Queue,
    pub github: &'a GitHub,
    pub db: &'a Db,
    /// Serialises fetches into the mirrors
    pub fetch_lock: &'a Mutex<()>,
}

impl Ctx<'_> {
    fn log_name(target: &Target) -> String {
        format!("{}.log", target.id().replace('/', "_"))
    }

    fn log_url(&self, job: u64, name: &str) -> Option<String> {
        self.cfg
            .public_url
            .as_ref()
            .map(|base| format!("{}/jobs/{job}/{name}", base.trim_end_matches('/')))
    }

    fn set_target(&self, job: u64, idx: usize, state: TargetState) {
        self.queue.update(job, |j| j.targets[idx].state = state);
    }
}

/// The repository of a job, if LSTR may still build it.
fn enabled_repo(db: &Db, job: &Job) -> Option<Repo> {
    db.repo(job.repo_id)
        .unwrap_or_else(|err| {
            warn!("Job {}: failed to read its repository: {err:#}", job.id);
            None
        })
        .filter(|r| r.state == RepoState::Approved && !r.private)
}

/// Deals with jobs a restart interrupted: their unfinished statuses become
/// errors on GitHub, and each one is queued again, unless a newer job for
/// the same PR replaces it, or its repository was disabled meanwhile.
pub fn recover(queue: &Queue, github: &GitHub, db: &Db) {
    // newest first, so an older job sees its PR's retry and is skipped
    for job in queue.take_interrupted() {
        let replaced = job.pr.is_some()
            && queue
                .snapshot()
                .iter()
                .any(|j| j.repo_id == job.repo_id && j.pr == job.pr && j.id > job.id);
        let repo = enabled_repo(db, &job);

        let (retry, note) = if replaced {
            (
                None,
                "Interrupted by a restart, replaced by a newer job".to_string(),
            )
        } else if repo.is_none() {
            (
                None,
                "Interrupted by a restart; the repository isn't enabled anymore".to_string(),
            )
        } else {
            let id = queue.push(super::webhook::Request {
                repo_id: job.repo_id,
                repo: job.repo.clone(),
                pr: job.pr,
                base: job.base.clone(),
                head: job.head.clone(),
            });
            (
                Some(id),
                format!("Interrupted by a restart, retrying as job {id}"),
            )
        };
        info!("Job {}: {note}", job.id);
        queue.update(job.id, |j| {
            j.message = Some(note.clone());
            j.retried_as = retry;
        });

        // Queued jobs never posted anything
        let Some(repo) = repo.or_else(|| db.repo(job.repo_id).ok().flatten()) else {
            continue;
        };
        if job.state != JobState::Running {
            continue;
        }
        let github = github.repo(&repo.full_name, repo.installation_id);
        for t in job
            .targets
            .iter()
            .filter(|t| matches!(t.state, TargetState::Pending | TargetState::Building))
        {
            github.status(
                &job.head,
                &format!("{AGGREGATE}/{}", t.id),
                State::Error,
                "Interrupted by a restart",
                None,
            );
        }
        github.status(&job.head, AGGREGATE, State::Error, &note, None);
    }
}

/// Runs a job to completion and posts its statuses.
pub fn run(ctx: &Ctx, job: &Job) {
    let Some(repo) = enabled_repo(ctx.db, job) else {
        warn!("Job {}: {} isn't enabled anymore", job.id, job.repo);
        ctx.queue.update(job.id, |j| {
            j.state = JobState::Error;
            j.finished = Some(super::queue::now());
            j.message = Some("The repository isn't enabled on LSTR anymore".into());
        });
        return;
    };
    let github = ctx.github.repo(&repo.full_name, repo.installation_id);

    github.status(
        &job.head,
        AGGREGATE,
        State::Pending,
        "Evaluating targets",
        None,
    );

    let (state, message) = match run_inner(ctx, &github, &repo, job) {
        Ok(true) => (JobState::Success, "All targets built".to_string()),
        Ok(false) => (JobState::Failure, "Some targets failed".to_string()),
        Err(err) => {
            error!("Job {} failed: {err:#}", job.id);
            (JobState::Error, format!("{err:#}"))
        }
    };

    let gh_state = match state {
        JobState::Success => State::Success,
        JobState::Failure => State::Failure,
        _ => State::Error,
    };
    // The error's last line is usually the most useful part
    let summary = message.lines().last().unwrap_or_default();
    github.status(&job.head, AGGREGATE, gh_state, summary, None);
    ctx.queue.update(job.id, |j| {
        j.state = state;
        j.finished = Some(super::queue::now());
        j.message = Some(message);
    });
    info!("Job {} finished: {state:?}", job.id);
}

/// Evaluates base and head in parallel. A missing or broken base only
/// means every target counts as changed; a broken head fails the job.
fn eval_refs(mirror: &Path, job: &Job) -> Result<(Drvs, Drvs)> {
    let head_oid = resolve(mirror, &job.head)?;
    // New branches have an all-zero base, and force-pushes can drop it
    let base_oid = resolve(mirror, &job.base).ok();

    let (base, head) = thread::scope(|s| {
        let base = s.spawn(|| base_oid.map(|oid| eval_drvs(mirror, &job.base, oid)));
        let head = s.spawn(|| eval_drvs(mirror, &job.head, head_oid));
        (base.join(), head.join())
    });

    let head = head.map_err(|_| anyhow!("Head evaluation panicked"))??;
    let base = match base.map_err(|_| anyhow!("Base evaluation panicked"))? {
        Some(Ok(base)) => base,
        Some(Err(err)) => {
            warn!(
                "Job {}: base evaluation failed, building everything: {err:#}",
                job.id
            );
            Drvs::new()
        }
        None => {
            warn!(
                "Job {}: base {:.8} not found, building everything",
                job.id, job.base
            );
            Drvs::new()
        }
    };
    Ok((base, head))
}

/// Returns whether every target succeeded.
fn run_inner(ctx: &Ctx, github: &Statuses, repo: &Repo, job: &Job) -> Result<bool> {
    // By id, so renames keep the mirror
    let mirror = ctx
        .cfg
        .state_dir
        .join("repos")
        .join(format!("{}.git", repo.id));
    {
        let _guard = ctx.fetch_lock.lock().unwrap();
        fetch(
            &mirror,
            &ctx.cfg.urls.clone_url(&repo.full_name),
            MIRROR_REFSPECS,
        )?;
    }

    let (base, head) = eval_refs(&mirror, job)?;
    info!("Job {}: {} targets", job.id, head.len());

    // Unchanged targets are settled right away, only the others are queued
    let mut todo = Vec::new();
    let mut statuses = Vec::new();
    for (id, (target, drv)) in &head {
        let unchanged = drv.is_some() && base.get(id).map(|(_, b)| b) == Some(drv);
        if unchanged {
            github.status(
                &job.head,
                &status_context(target),
                State::Success,
                "Unchanged",
                None,
            );
        } else {
            github.status(
                &job.head,
                &status_context(target),
                State::Pending,
                "Queued",
                None,
            );
            todo.push((statuses.len(), target, drv.as_deref()));
        }
        statuses.push(TargetStatus {
            id: id.clone(),
            state: if unchanged {
                TargetState::Unchanged
            } else {
                TargetState::Pending
            },
            log: None,
        });
    }
    info!("Job {}: {} targets to build", job.id, todo.len());
    ctx.queue.update(job.id, |j| j.targets = statuses);

    let job_dir = ctx.queue.job_dir(job.id);
    let mut all_ok = true;

    for (idx, t, drv) in todo {
        let context = status_context(t);
        let name = Ctx::log_name(t);
        let log_path = job_dir.join(&name);
        let url = ctx.log_url(job.id, &name);
        ctx.queue
            .update(job.id, |j| j.targets[idx].log = Some(name.clone()));
        ctx.set_target(job.id, idx, TargetState::Building);
        github.status(
            &job.head,
            &context,
            State::Pending,
            "Building",
            url.as_deref(),
        );

        match build_one(&log_path, drv) {
            Ok(()) => {
                ctx.set_target(job.id, idx, TargetState::Success);
                github.status(&job.head, &context, State::Success, "Built", url.as_deref());
            }
            Err(err) => {
                // Keep the error next to the build output
                if let Ok(mut f) = File::options().create(true).append(true).open(&log_path) {
                    let _ = writeln!(f, "\nLSTR: {err:#}");
                }
                ctx.set_target(job.id, idx, TargetState::Failure);
                github.status(
                    &job.head,
                    &context,
                    State::Failure,
                    &format!("{err}"),
                    url.as_deref(),
                );
                all_ok = false;
            }
        }
    }

    Ok(all_ok)
}

fn build_one(log_path: &Path, drv: Option<&str>) -> Result<()> {
    let log = File::create(log_path)
        .with_context(|| format!("Failed to create '{}'", log_path.display()))?;
    let Some(drv) = drv else {
        bail!("Evaluation failed");
    };
    build_drv(drv, &log)
}

fn status_context(t: &Target) -> String {
    format!("{AGGREGATE}/{}", t.id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::webhook::Request;

    fn req(pr: Option<u64>, head: &str) -> Request {
        Request {
            repo_id: 1,
            repo: "o/r".into(),
            pr,
            base: "base".into(),
            head: head.into(),
        }
    }

    #[test]
    fn restart_retries_interrupted_jobs() {
        let dir = tempdir::TempDir::new("lstr-test").unwrap();
        let (running, replaced, queued, push) = {
            let q = Queue::new(dir.path().to_path_buf());
            let running = q.push(req(Some(1), "a"));
            q.take(); // PR 1 starts...
            let replaced = q.push(req(Some(2), "b"));
            q.take(); // ...and so does PR 2,
            q.push(req(Some(2), "c")); // which gets a newer push
            let push = q.push(req(None, "d"));
            (running, replaced, q.snapshot()[1].id, push)
            // lstr stops here
        };

        // dry-run: statuses are only logged
        let github = GitHub::new(None, Default::default());
        let db = Db::in_memory().unwrap();
        let info = crate::server::db::RepoInfo {
            id: 1,
            full_name: "o/r".into(),
            private: false,
        };
        db.upsert_installation(1, "o", 0).unwrap();
        db.add_repo(&info, 1, Some(1), true, 0).unwrap();
        let q = Queue::new(dir.path().to_path_buf());
        recover(&q, &github, &db);

        let jobs = q.snapshot();
        let get = |id| jobs.iter().find(|j| j.id == id).unwrap();
        for id in [running, replaced, queued, push] {
            assert_eq!(get(id).state, JobState::Error, "job {id}");
        }

        // PR 1 and the push are retried; PR 2 is retried once, from its newest job
        let retried: Vec<_> = jobs
            .iter()
            .filter(|j| j.state == JobState::Queued)
            .collect();
        let heads: Vec<_> = retried.iter().map(|j| j.head.as_str()).collect();
        assert_eq!(retried.len(), 3, "{heads:?}");
        for head in ["a", "c", "d"] {
            assert!(heads.contains(&head), "{heads:?}");
        }
        assert!(get(running).retried_as.is_some());
        assert_eq!(get(replaced).retried_as, None);
        assert!(
            get(replaced)
                .message
                .as_deref()
                .unwrap()
                .contains("newer job")
        );
        assert!(get(running).finished.is_some());

        // The retries run: the workers get them
        assert_eq!(q.take().state, JobState::Running);
    }

    #[test]
    fn restart_skips_disabled_repos() {
        let dir = tempdir::TempDir::new("lstr-test").unwrap();
        let id = Queue::new(dir.path().to_path_buf()).push(req(Some(1), "a"));

        // The repository was never approved
        let db = Db::in_memory().unwrap();
        let q = Queue::new(dir.path().to_path_buf());
        recover(&q, &GitHub::new(None, Default::default()), &db);
        let jobs = q.snapshot();
        assert_eq!(jobs.len(), 1, "not retried");
        assert_eq!(jobs[0].id, id);
        assert!(
            jobs[0]
                .message
                .as_deref()
                .unwrap()
                .contains("isn't enabled")
        );
    }
}
