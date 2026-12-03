use std::{fs::File, io::Write as _, path::Path, sync::Mutex};

use anyhow::{Context as _, Result};
use log::{error, info};

use super::{
    Config,
    github::{GitHub, State},
    queue::{Job, JobState, Queue, TargetState, TargetStatus},
};
use crate::{
    build::build_target,
    git::{MIRROR_REFSPECS, checkout, fetch, resolve},
    target::diff_target,
    targets::{Target, list_targets},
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
        j.message = Some(message);
    });
    info!("Job {} finished: {state:?}", job.id);
}

/// Returns whether every target succeeded.
fn run_inner(ctx: &Ctx, job: &Job) -> Result<bool> {
    let mirror = ctx.cfg.state_dir.join("mirror.git");
    {
        let _guard = ctx.fetch_lock.lock().unwrap();
        fetch(&mirror, &ctx.cfg.url, MIRROR_REFSPECS)?;
    }

    let head_oid = resolve(&mirror, &job.head)?;
    // New branches have an all-zero base, and force-pushes can drop it:
    // without a base, every target is considered changed.
    let has_base = resolve(&mirror, &job.base).is_ok();

    let targets = list_targets(&mirror, &job.head, true)?;
    info!("Job {}: {} targets", job.id, targets.len());
    ctx.queue.update(job.id, |j| {
        j.targets = targets
            .iter()
            .map(|t| TargetStatus {
                id: t.id(),
                state: TargetState::Pending,
                log: None,
            })
            .collect();
    });
    for t in &targets {
        ctx.github
            .status(&job.head, &status_context(t), State::Pending, "Queued", None);
    }

    let job_dir = ctx.queue.job_dir(job.id);
    // One checkout of head, shared by all builds of this job
    let (head_path, _head_dir) = checkout(&mirror, head_oid)?;
    let mut all_ok = true;

    for (idx, t) in targets.iter().enumerate() {
        let context = status_context(t);
        let name = Ctx::log_name(t);
        let log_path = job_dir.join(&name);
        let url = ctx.log_url(job.id, &name);
        ctx.queue
            .update(job.id, |j| j.targets[idx].log = Some(name.clone()));

        let ok = match build_one(ctx, &mirror, &head_path, &log_path, job, idx, t, has_base) {
            Ok(Outcome::Unchanged) => {
                ctx.set_target(job.id, idx, TargetState::Unchanged);
                ctx.github
                    .status(&job.head, &context, State::Success, "Unchanged", None);
                true
            }
            Ok(Outcome::Built) => {
                ctx.set_target(job.id, idx, TargetState::Success);
                ctx.github
                    .status(&job.head, &context, State::Success, "Built", url.as_deref());
                true
            }
            Err(err) => {
                // Keep the error next to the build output
                if let Ok(mut f) = File::options().create(true).append(true).open(&log_path) {
                    let _ = writeln!(f, "\nlstr: {err:#}");
                }
                ctx.set_target(job.id, idx, TargetState::Failure);
                let summary = format!("{err}");
                ctx.github
                    .status(&job.head, &context, State::Failure, &summary, url.as_deref());
                false
            }
        };
        all_ok &= ok;
    }

    Ok(all_ok)
}

enum Outcome {
    Unchanged,
    Built,
}

fn build_one(
    ctx: &Ctx,
    mirror: &Path,
    head_path: &Path,
    log_path: &Path,
    job: &Job,
    idx: usize,
    t: &Target,
    has_base: bool,
) -> Result<Outcome> {
    if has_base {
        let changed = diff_target(
            &t.name,
            &t.target_type,
            t.system.as_deref(),
            mirror,
            &job.base,
            &job.head,
            true,
        )?;
        if !changed {
            return Ok(Outcome::Unchanged);
        }
    }

    ctx.set_target(job.id, idx, TargetState::Building);
    let log = File::create(log_path)
        .with_context(|| format!("Failed to create '{}'", log_path.display()))?;
    build_target(
        t.system.as_deref(),
        &t.name,
        &t.target_type,
        head_path,
        Some(&log),
    )?;
    Ok(Outcome::Built)
}

fn status_context(t: &Target) -> String {
    format!("{AGGREGATE}/{}", t.id())
}
