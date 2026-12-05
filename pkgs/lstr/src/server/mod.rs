//! `lstr serve`: the LSTR website. Receives GitHub webhooks, runs
//! list → changed → build locally, reports commit statuses, and lets people
//! sign in with GitHub.

mod auth;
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

use self::{auth::OAuth, db::Db, github::GitHub, queue::Queue};

pub struct Config {
    pub listen: String,
    pub state_dir: PathBuf,
    /// `owner/name`, checked against webhook payloads
    pub repo: String,
    /// Clone URL of the repo
    pub url: String,
    /// Branch whose pushes are checked
    pub branch: String,
    pub secret: Vec<u8>,
    /// No token means dry-run: statuses are only logged
    pub token: Option<String>,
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

pub fn serve(cfg: Config) -> Result<()> {
    fs::create_dir_all(&cfg.state_dir)
        .with_context(|| format!("Failed to create '{}'", cfg.state_dir.display()))?;
    if cfg.token.is_none() {
        warn!("No GitHub token: statuses will only be logged");
    }

    let db = Arc::new(Db::open(&cfg.state_dir.join("lstr.db"))?);
    if let Ok(n) = db.purge_expired_sessions(queue::now() as i64)
        && n > 0
    {
        info!("Removed {n} expired sessions");
    }
    let oauth = match (&cfg.oauth, &cfg.public_url) {
        (Some((id, secret)), Some(url)) => {
            Some(Arc::new(OAuth::new(id.clone(), secret.clone(), url)))
        }
        (Some(_), None) => {
            warn!("GitHub sign-in needs --public-url for its callback: disabled");
            None
        }
        (None, _) => {
            warn!("No GitHub OAuth app: signing in is disabled");
            None
        }
    };

    let cfg = Arc::new(cfg);
    let queue = Queue::new(cfg.state_dir.clone());
    let github = Arc::new(GitHub::new(cfg.repo.clone(), cfg.token.clone()));
    // Before the workers start, so the retries' statuses come after these
    pipeline::recover(&queue, &github);
    let fetch_lock = Arc::new(Mutex::new(()));

    for n in 0..cfg.jobs.max(1) {
        let (cfg, queue, github, fetch_lock) = (
            cfg.clone(),
            queue.clone(),
            github.clone(),
            fetch_lock.clone(),
        );
        thread::Builder::new()
            .name(format!("worker-{n}"))
            .spawn(move || {
                let ctx = pipeline::Ctx {
                    cfg: &cfg,
                    queue: &queue,
                    github: &github,
                    fetch_lock: &fetch_lock,
                };
                loop {
                    let job = queue.take();
                    info!("Job {} started: {:.8}..{:.8}", job.id, job.base, job.head);
                    pipeline::run(&ctx, &job);
                }
            })?;
    }

    // Builds run on the worker threads above; tokio only serves the website
    let state = web::AppState {
        cfg: cfg.clone(),
        queue,
        db,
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
