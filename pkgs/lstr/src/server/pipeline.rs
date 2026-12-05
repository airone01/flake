use std::{fs::File, io::Write as _, path::Path, sync::Mutex, thread};

use anyhow::{Context as _, Result, anyhow, bail};
use log::{error, info, warn};

use super::{
    Config,
    github::{GitHub, State},
    queue::{Job, JobState, Queue, TargetState, TargetStatus},
};
use crate::{
    build::build_drv,
    drvs::{Drvs, eval_drvs},
    git::{MIRROR_REFSPECS, fetch, resolve},
    targets::Target,
};

/// Status context that sums up a whole job. Make this one required on main.
pub const AGGREGATE: &str = "lstr";

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub queue: &'a Queue,
    pub github: &'a GitHub,
    /// Serialises fetches into the shared mirror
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

/// Runs a job to completion and posts its statuses.
pub fn run(ctx: &Ctx, job: &Job) {
    ctx.github
        .status(&job.head, AGGREGATE, State::Pending, "Evaluating targets", None);

    let (state, message) = match run_inner(ctx, job) {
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
    ctx.github.status(&job.head, AGGREGATE, gh_state, summary, None);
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
            warn!("Job {}: base evaluation failed, building everything: {err:#}", job.id);
            Drvs::new()
        }
        None => {
            warn!("Job {}: base {:.8} not found, building everything", job.id, job.base);
            Drvs::new()
        }
    };
    Ok((base, head))
}

/// Returns whether every target succeeded.
fn run_inner(ctx: &Ctx, job: &Job) -> Result<bool> {
    let mirror = ctx.cfg.state_dir.join("mirror.git");
    {
        let _guard = ctx.fetch_lock.lock().unwrap();
        fetch(&mirror, &ctx.cfg.url, MIRROR_REFSPECS)?;
    }

    let (base, head) = eval_refs(&mirror, job)?;
    info!("Job {}: {} targets", job.id, head.len());

    // Unchanged targets are settled right away, only the others are queued
    let mut todo = Vec::new();
    let mut statuses = Vec::new();
    for (id, (target, drv)) in &head {
        let unchanged = drv.is_some() && base.get(id).map(|(_, b)| b) == Some(drv);
        if unchanged {
            ctx.github
                .status(&job.head, &status_context(target), State::Success, "Unchanged", None);
        } else {
            ctx.github
                .status(&job.head, &status_context(target), State::Pending, "Queued", None);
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
        ctx.github
            .status(&job.head, &context, State::Pending, "Building", url.as_deref());

        match build_one(&log_path, drv) {
            Ok(()) => {
                ctx.set_target(job.id, idx, TargetState::Success);
                ctx.github
                    .status(&job.head, &context, State::Success, "Built", url.as_deref());
            }
            Err(err) => {
                // Keep the error next to the build output
                if let Ok(mut f) = File::options().create(true).append(true).open(&log_path) {
                    let _ = writeln!(f, "\nlstr: {err:#}");
                }
                ctx.set_target(job.id, idx, TargetState::Failure);
                ctx.github
                    .status(&job.head, &context, State::Failure, &format!("{err}"), url.as_deref());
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
