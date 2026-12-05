use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use log::warn;
use serde::{Deserialize, Serialize};

use super::webhook::Request;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Running,
    Success,
    Failure,
    Error,
    Superseded,
}

impl JobState {
    pub fn is_active(self) -> bool {
        matches!(self, JobState::Queued | JobState::Running)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetState {
    Pending,
    Unchanged,
    Building,
    Success,
    Failure,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetStatus {
    pub id: String,
    pub state: TargetState,
    pub log: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: u64,
    pub pr: Option<u64>,
    pub base: String,
    pub head: String,
    pub state: JobState,
    /// Unix seconds
    pub created: u64,
    #[serde(default)]
    pub started: Option<u64>,
    #[serde(default)]
    pub finished: Option<u64>,
    pub message: Option<String>,
    pub targets: Vec<TargetStatus>,
}

/// Recent jobs (for `GET /`) and the queue of job ids waiting for a worker.
pub struct Queue {
    jobs: Mutex<VecDeque<Job>>,
    pending: Mutex<VecDeque<u64>>,
    wake: Condvar,
    next_id: AtomicU64,
    state_dir: PathBuf,
}

const KEEP_JOBS: usize = 100;

/// Reads the most recent saved jobs, oldest first. Jobs that were queued or
/// running when lstr stopped are marked as errors: nothing will finish them.
fn load_jobs(state_dir: &std::path::Path) -> VecDeque<Job> {
    let Ok(entries) = fs::read_dir(state_dir.join("jobs")) else {
        return VecDeque::new();
    };
    let mut jobs: Vec<Job> = entries
        .filter_map(|e| {
            let data = fs::read(e.ok()?.path().join("job.json")).ok()?;
            serde_json::from_slice(&data).ok()
        })
        .collect();
    jobs.sort_by_key(|j| j.id);
    let skip = jobs.len().saturating_sub(KEEP_JOBS);
    jobs.into_iter()
        .skip(skip)
        .map(|mut j| {
            if j.state.is_active() {
                j.state = JobState::Error;
                j.message = Some("Interrupted: lstr restarted".into());
            }
            j
        })
        .collect()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

impl Queue {
    pub fn new(state_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            // Millisecond start time keeps ids unique across restarts
            next_id: AtomicU64::new(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or_default(),
            ),
            jobs: Mutex::new(load_jobs(&state_dir)),
            state_dir,
        })
    }

    pub fn get(&self, id: u64) -> Option<Job> {
        self.jobs.lock().unwrap().iter().find(|j| j.id == id).cloned()
    }

    pub fn job_dir(&self, id: u64) -> PathBuf {
        self.state_dir.join("jobs").join(id.to_string())
    }

    /// Queues a request. Queued jobs for the same PR are superseded.
    pub fn push(&self, req: Request) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let job = Job {
            id,
            pr: req.pr,
            base: req.base,
            head: req.head,
            state: JobState::Queued,
            created: now(),
            started: None,
            finished: None,
            message: None,
            targets: Vec::new(),
        };
        {
            let mut jobs = self.jobs.lock().unwrap();
            if let Some(pr) = job.pr {
                for old in jobs.iter_mut() {
                    if old.pr == Some(pr) && old.state == JobState::Queued {
                        old.state = JobState::Superseded;
                        self.persist(old);
                    }
                }
            }
            self.persist(&job);
            jobs.push_back(job);
            while jobs.len() > KEEP_JOBS {
                jobs.pop_front();
            }
        }
        self.pending.lock().unwrap().push_back(id);
        self.wake.notify_one();
        id
    }

    /// Blocks until a runnable job is available, and marks it running.
    pub fn take(&self) -> Job {
        loop {
            let id = {
                let mut pending = self.pending.lock().unwrap();
                loop {
                    match pending.pop_front() {
                        Some(id) => break id,
                        None => pending = self.wake.wait(pending).unwrap(),
                    }
                }
            };
            let started = self.update(id, |job| {
                if job.state == JobState::Queued {
                    job.state = JobState::Running;
                    job.started = Some(now());
                }
            });
            if let Some(job) = started.filter(|j| j.state == JobState::Running) {
                return job;
            }
        }
    }

    /// Applies `f` to a job, persists it, and returns a copy.
    pub fn update(&self, id: u64, f: impl FnOnce(&mut Job)) -> Option<Job> {
        let mut jobs = self.jobs.lock().unwrap();
        let job = jobs.iter_mut().find(|j| j.id == id)?;
        f(job);
        self.persist(job);
        Some(job.clone())
    }

    pub fn snapshot(&self) -> Vec<Job> {
        self.jobs.lock().unwrap().iter().rev().cloned().collect()
    }

    fn persist(&self, job: &Job) {
        let dir = self.job_dir(job.id);
        let res = fs::create_dir_all(&dir).and_then(|()| {
            fs::write(
                dir.join("job.json"),
                serde_json::to_vec_pretty(job).unwrap_or_default(),
            )
        });
        if let Err(err) = res {
            warn!("Failed to persist job {}: {err}", job.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(pr: u64, head: &str) -> Request {
        Request {
            pr: Some(pr),
            base: "base".into(),
            head: head.into(),
        }
    }

    #[test]
    fn supersedes_queued_jobs_of_same_pr() {
        let dir = tempdir::TempDir::new("lstr-test").unwrap();
        let q = Queue::new(dir.path().to_path_buf());
        q.push(req(1, "a"));
        q.push(req(2, "x"));
        let last = q.push(req(1, "b"));

        // PR 1's first job is skipped
        assert_eq!(q.take().head, "x");
        let job = q.take();
        assert_eq!((job.id, job.head.as_str()), (last, "b"));
        assert!(dir.path().join(format!("jobs/{last}/job.json")).exists());
    }
}
