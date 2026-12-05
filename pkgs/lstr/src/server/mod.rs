//! `lstr serve`: receives GitHub webhooks and runs list → changed → build
//! locally, reporting commit statuses.

mod github;
mod html;
mod pipeline;
mod queue;
mod webhook;

use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

use anyhow::{Context as _, Result, anyhow};
use log::{info, warn};
use tiny_http::{Header, Method, Request, Response, Server};

use self::{github::GitHub, queue::Queue};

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
}

/// GitHub payloads are capped at 25 MB
const MAX_BODY: u64 = 25 * 1024 * 1024;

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

    let cfg = Arc::new(cfg);
    let queue = Queue::new(cfg.state_dir.clone());
    let github = Arc::new(GitHub::new(cfg.repo.clone(), cfg.token.clone()));
    // Before the workers start, so the retries' statuses come after these
    pipeline::recover(&queue, &github);
    let fetch_lock = Arc::new(Mutex::new(()));

    for n in 0..cfg.jobs.max(1) {
        let (cfg, queue, github, fetch_lock) =
            (cfg.clone(), queue.clone(), github.clone(), fetch_lock.clone());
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

    let server = Server::http(&cfg.listen).map_err(|e| anyhow!("Failed to listen on {}: {e}", cfg.listen))?;
    info!("Listening on {}", cfg.listen);

    for req in server.incoming_requests() {
        let res = handle(&cfg, &queue, req);
        if let Err(err) = res {
            warn!("Failed to answer request: {err}");
        }
    }
    Ok(())
}

fn header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

fn content_type(value: &str) -> Header {
    Header::from_bytes("Content-Type", value).unwrap()
}

fn html(code: u16, body: String) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(code)
        .with_header(content_type("text/html; charset=utf-8"))
}

fn json(value: &impl serde::Serialize) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(serde_json::to_vec_pretty(value).unwrap_or_default())
        .with_header(content_type("application/json"))
}

fn text(code: u16, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_status_code(code)
}

fn handle(cfg: &Config, queue: &Queue, mut req: Request) -> std::io::Result<()> {
    let url = req.url().to_string();
    let path = url.split_once('?').map_or(url.as_str(), |(path, _)| path);
    match (req.method(), path) {
        (Method::Post, "/webhook") => {
            let mut body = Vec::new();
            req.as_reader().take(MAX_BODY).read_to_end(&mut body)?;

            if !webhook::verify(&cfg.secret, &body, header(&req, "X-Hub-Signature-256")) {
                warn!("Rejected webhook with a bad signature");
                return req.respond(text(401, "bad signature"));
            }
            let event = header(&req, "X-GitHub-Event").unwrap_or_default().to_string();
            match webhook::parse(&event, &body, &cfg.repo, &cfg.branch) {
                Ok(Some(r)) => {
                    let id = queue.push(r);
                    info!("Queued job {id} from '{event}'");
                    req.respond(text(202, &format!("queued {id}\n")))
                }
                Ok(None) => req.respond(text(200, "ignored\n")),
                Err(err) => {
                    warn!("Bad '{event}' webhook: {err:#}");
                    req.respond(text(400, &format!("{err:#}\n")))
                }
            }
        }
        (Method::Get, "/") => req.respond(html(200, html::index(&cfg.repo, &queue.snapshot()))),
        (Method::Get, "/jobs.json") => req.respond(json(&queue.snapshot())),
        (Method::Get, path) if path.starts_with("/jobs/") => {
            let rest = &path["/jobs/".len()..];
            if let Some(id) = rest.strip_suffix(".json").and_then(|id| id.parse().ok()) {
                return match queue.get(id) {
                    Some(job) => req.respond(json(&job)),
                    None => req.respond(text(404, "not found\n")),
                };
            }
            if let Some(job) = rest.parse().ok().and_then(|id| queue.get(id)) {
                return req.respond(html(200, html::job(&cfg.repo, &job)));
            }
            match log_path(queue, path).and_then(|file| fs::File::open(file).ok()) {
                Some(f) => req.respond(
                    Response::from_file(f).with_header(content_type("text/plain; charset=utf-8")),
                ),
                None => req.respond(html(404, html::not_found(&cfg.repo))),
            }
        }
        (Method::Get, _) => req.respond(html(404, html::not_found(&cfg.repo))),
        _ => req.respond(text(405, "method not allowed\n")),
    }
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
