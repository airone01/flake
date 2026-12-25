//! The website: jobs, repositories, accounts, and the GitHub App's webhook.

use std::sync::Arc;

use axum::{
    Form, Router,
    body::Bytes,
    extract::{FromRequestParts, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use log::{info, warn};
use serde::Deserialize;

use super::{
    Config,
    auth::{OAuth, Viewer, safe_next, same_secret},
    db::{Db, Repo, RepoState},
    github::GitHub,
    html::{self, Layout, RepoControls},
    log_path,
    queue::{Queue, now},
    sync_installations,
    webhook::{self, Event},
};

const SESSION_COOKIE: &str = "lstr_session";
const STATE_COOKIE: &str = "lstr_oauth_state";
const NEXT_COOKIE: &str = "lstr_oauth_next";
/// 30 days
const SESSION_TTL: i64 = 30 * 24 * 3600;
/// GitHub payloads are capped at 25 MB
const MAX_BODY: usize = 25 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub queue: Arc<Queue>,
    pub db: Arc<Db>,
    pub github: Arc<GitHub>,
    pub oauth: Option<Arc<OAuth>>,
}

impl AppState {
    /// Cookies are only sent over HTTPS when LSTR is served over HTTPS.
    fn secure(&self) -> bool {
        self.cfg
            .public_url
            .as_deref()
            .is_some_and(|u| u.starts_with("https://"))
    }

    fn cookie(&self, name: &'static str, value: String, max_age: i64) -> Cookie<'static> {
        Cookie::build((name, value))
            .path("/")
            .http_only(true)
            .secure(self.secure())
            .same_site(SameSite::Lax)
            .max_age(cookie::time::Duration::seconds(max_age))
            .build()
    }

    fn removal(&self, name: &'static str) -> Cookie<'static> {
        Cookie::build((name, "")).path("/").removal().build()
    }
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let mut viewer = Viewer {
            login_enabled: state.oauth.is_some(),
            ..Viewer::default()
        };
        if let Some(token) = jar.get(SESSION_COOKIE).map(Cookie::value) {
            match state.db.session(token, now() as i64) {
                Ok(Some((user, csrf))) => {
                    viewer.admin = state.cfg.is_admin(&user.login);
                    viewer.user = Some(user);
                    viewer.csrf = Some(csrf);
                }
                Ok(None) => {}
                Err(err) => warn!("Session lookup failed: {err:#}"),
            }
        }
        Ok(viewer)
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/jobs.json", get(jobs_json))
        .route("/jobs/{job}", get(job))
        .route("/jobs/{job}/{log}", get(job_log))
        .route("/webhook", post(github_webhook))
        .route("/login", get(login))
        .route("/register", get(register))
        .route("/auth/github", get(github_start))
        .route("/auth/github/callback", get(github_callback))
        .route("/logout", post(logout))
        .route("/account", get(account))
        .route("/account/sessions/revoke", post(revoke_sessions))
        .route("/account/delete", post(delete_account))
        .route("/repos", get(repos))
        .route("/repos/{owner}/{name}", get(repo).post(repo_action))
        .route("/admin", get(admin))
        .route("/admin/sync", post(admin_sync))
        .fallback(not_found)
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .layer(axum::middleware::map_response(security_headers))
        .with_state(state)
}

/// No scripts anywhere, avatars from GitHub only, no framing.
async fn security_headers(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; img-src https://avatars.githubusercontent.com; \
             form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    res
}

fn layout<'a>(_state: &'a AppState, viewer: &'a Viewer) -> Layout<'a> {
    Layout { viewer }
}

fn page(status: StatusCode, body: String) -> Response {
    (status, Html(body)).into_response()
}

fn message(
    state: &AppState,
    viewer: &Viewer,
    status: StatusCode,
    title: &str,
    text: &str,
) -> Response {
    page(status, html::message(&layout(state, viewer), title, text))
}

// --- Jobs

async fn index(State(state): State<AppState>, viewer: Viewer) -> Response {
    page(
        StatusCode::OK,
        html::index(&layout(&state, &viewer), &state.queue.snapshot()),
    )
}

async fn jobs_json(State(state): State<AppState>) -> Response {
    axum::Json(state.queue.snapshot()).into_response()
}

async fn job(State(state): State<AppState>, viewer: Viewer, Path(job): Path<String>) -> Response {
    if let Some(id) = job.strip_suffix(".json").and_then(|id| id.parse().ok()) {
        return match state.queue.get(id) {
            Some(job) => axum::Json(job).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    match job.parse().ok().and_then(|id| state.queue.get(id)) {
        Some(job) => page(StatusCode::OK, html::job(&layout(&state, &viewer), &job)),
        None => not_found(State(state), viewer).await,
    }
}

async fn job_log(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((job, log)): Path<(String, String)>,
) -> Response {
    let file = log_path(&state.queue, &format!("/jobs/{job}/{log}"));
    match file {
        Some(file) => match tokio::fs::read(file).await {
            Ok(data) => {
                ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], data).into_response()
            }
            Err(_) => not_found(State(state), viewer).await,
        },
        None => not_found(State(state), viewer).await,
    }
}

async fn not_found(State(state): State<AppState>, viewer: Viewer) -> Response {
    page(
        StatusCode::NOT_FOUND,
        html::not_found(&layout(&state, &viewer)),
    )
}

// --- GitHub webhook

async fn github_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    if !webhook::verify(&state.cfg.secret, &body, header("X-Hub-Signature-256")) {
        warn!(
            "Rejected webhook ({}) with a bad signature",
            header("X-GitHub-Delivery").unwrap_or("-")
        );
        return (StatusCode::UNAUTHORIZED, "bad signature\n").into_response();
    }
    let event = header("X-GitHub-Event").unwrap_or_default().to_string();
    // Matches GitHub's "Recent Deliveries"
    let delivery = header("X-GitHub-Delivery").unwrap_or("-");
    match webhook::parse(&event, &body).and_then(|e| handle_event(&state, e)) {
        Ok(Handled::Queued(id)) => {
            info!("Webhook '{event}' ({delivery}): queued job {id}");
            (StatusCode::ACCEPTED, format!("queued {id}\n")).into_response()
        }
        Ok(Handled::Done(what)) => {
            info!("Webhook '{event}' ({delivery}): {what}");
            (StatusCode::OK, format!("{what}\n")).into_response()
        }
        Err(err) => {
            warn!("Bad '{event}' webhook ({delivery}): {err:#}");
            (StatusCode::BAD_REQUEST, format!("{err:#}\n")).into_response()
        }
    }
}

enum Handled {
    Queued(u64),
    /// What happened, for GitHub's delivery log
    Done(&'static str),
}

fn handle_event(state: &AppState, event: Event) -> anyhow::Result<Handled> {
    let db = &state.db;
    let t = now() as i64;
    match event {
        Event::Ignored => Ok(Handled::Done("ignored")),
        Event::Added {
            installation,
            repos,
            sender,
        } => {
            db.upsert_installation(installation.id, &installation.account.login, t)?;
            // Admins don't need to approve their own repositories
            let approve = state.cfg.is_admin(&sender.login);
            for repo in &repos {
                let repo = db.add_repo(repo, installation.id, Some(sender.id), approve, t)?;
                info!(
                    "{} added {} ({})",
                    sender.login,
                    repo.full_name,
                    repo.state.as_str()
                );
            }
            Ok(Handled::Done("added"))
        }
        Event::Removed { repos } => {
            db.detach_repos(&repos)?;
            Ok(Handled::Done("removed"))
        }
        Event::Uninstalled { installation } => {
            info!("Installation {installation} removed");
            db.delete_installation(installation)?;
            Ok(Handled::Done("uninstalled"))
        }
        Event::Build {
            repo,
            branch,
            push,
            request,
        } => {
            let Some(known) = db.repo(repo.id)? else {
                return Ok(Handled::Done("unknown repository"));
            };
            db.refresh_repo(&repo)?;
            if repo.private {
                return Ok(Handled::Done("private repositories aren't supported"));
            }
            if !known.builds() {
                return Ok(Handled::Done("repository not enabled"));
            }
            // `branch` is always this repository's own, never a fork's, so a
            // fork can't dodge checks by matching the skip pattern.
            if state.cfg.skip_branch(&branch) {
                return Ok(Handled::Done("skipped branch"));
            }
            if let Some(default) = push
                && branch != *known.branch.as_ref().unwrap_or(&default)
            {
                return Ok(Handled::Done("other branch"));
            }
            Ok(Handled::Queued(state.queue.push(request)))
        }
    }
}

// --- Repositories

async fn repos(State(state): State<AppState>, viewer: Viewer) -> Response {
    let repos = state.db.repos().unwrap_or_else(|err| {
        warn!("Failed to list repositories: {err:#}");
        Vec::new()
    });
    page(
        StatusCode::OK,
        html::repos(
            &layout(&state, &viewer),
            &repos,
            state.github.install_url().as_deref(),
        ),
    )
}

/// Owners manage their repositories, admins all of them.
fn can_manage(viewer: &Viewer, repo: &Repo) -> bool {
    viewer
        .user
        .as_ref()
        .is_some_and(|u| viewer.admin || repo.requested_by == Some(u.github_id))
}

/// Pending, rejected and private repositories are only shown to whoever
/// can manage them.
fn visible_repo(state: &AppState, viewer: &Viewer, owner: &str, name: &str) -> Option<Repo> {
    let repo = state
        .db
        .repo_by_name(&format!("{owner}/{name}"))
        .ok()
        .flatten()?;
    let public = repo.state == RepoState::Approved && !repo.private;
    (public || can_manage(viewer, &repo)).then_some(repo)
}

async fn repo(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    let Some(repo) = visible_repo(&state, &viewer, &owner, &name) else {
        return not_found(State(state), viewer).await;
    };
    let jobs: Vec<_> = state
        .queue
        .snapshot()
        .into_iter()
        .filter(|j| j.repo_id == repo.id)
        .collect();
    let controls = viewer
        .csrf
        .as_deref()
        .filter(|_| can_manage(&viewer, &repo))
        .map(|csrf| RepoControls {
            csrf,
            admin: viewer.admin,
        });
    page(
        StatusCode::OK,
        html::repo(&layout(&state, &viewer), &repo, &jobs, controls.as_ref()),
    )
}

#[derive(Deserialize)]
struct RepoForm {
    csrf: String,
    action: String,
    branch: Option<String>,
    confirm: Option<String>,
}

/// Git allows more, but this covers real branch names and keeps them safe
/// to show and compare.
fn valid_branch(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= 255
        && !b.starts_with(['-', '/', '.'])
        && !b.ends_with(['/', '.'])
        && !b.contains("..")
        && !b.contains("//")
        && b.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
}

async fn repo_action(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((owner, name)): Path<(String, String)>,
    Form(form): Form<RepoForm>,
) -> Response {
    let forbidden = |state: &AppState, viewer: &Viewer| {
        message(
            state,
            viewer,
            StatusCode::FORBIDDEN,
            "Not allowed",
            "That form expired, or you can't manage this repository.",
        )
    };
    let csrf_ok = viewer
        .csrf
        .as_deref()
        .is_some_and(|c| same_secret(c, &form.csrf));
    let Some(repo) =
        visible_repo(&state, &viewer, &owner, &name).filter(|r| csrf_ok && can_manage(&viewer, r))
    else {
        return forbidden(&state, &viewer);
    };
    let who = viewer.user.as_ref().map_or("?", |u| u.login.as_str());
    let db = &state.db;
    let back = Redirect::to(&format!("/repos/{}", repo.full_name)).into_response();

    let res = match form.action.as_str() {
        "approve" if viewer.admin && !repo.private => {
            db.set_repo_state(repo.id, RepoState::Approved)
        }
        "reject" if viewer.admin => db.set_repo_state(repo.id, RepoState::Rejected),
        "pause" => db.set_repo_paused(repo.id, true),
        "resume" => db.set_repo_paused(repo.id, false),
        "branch" => {
            let branch = form.branch.as_deref().map(str::trim).unwrap_or_default();
            if !branch.is_empty() && !valid_branch(branch) {
                return message(
                    &state,
                    &viewer,
                    StatusCode::BAD_REQUEST,
                    "Invalid branch",
                    "Branch names may use letters, digits, '-', '_', '.' and '/'.",
                );
            }
            db.set_repo_branch(repo.id, Some(branch).filter(|b| !b.is_empty()))
        }
        "remove" if form.confirm.as_deref() == Some("yes") => {
            if let Err(err) = db.delete_repo(repo.id) {
                warn!("Failed to remove {}: {err:#}", repo.full_name);
            }
            info!("{who} removed {}", repo.full_name);
            return Redirect::to("/account").into_response();
        }
        "remove" => return back,
        _ => return forbidden(&state, &viewer),
    };
    match res {
        Ok(()) => {
            info!("{who}: {} on {}", form.action, repo.full_name);
            back
        }
        Err(err) => {
            warn!("Failed to {} {}: {err:#}", form.action, repo.full_name);
            message(
                &state,
                &viewer,
                StatusCode::INTERNAL_SERVER_ERROR,
                "Error",
                "That didn't work. Try again.",
            )
        }
    }
}

async fn admin(State(state): State<AppState>, viewer: Viewer) -> Response {
    let Some(csrf) = viewer.csrf.as_deref().filter(|_| viewer.admin) else {
        return not_found(State(state), viewer).await;
    };
    let repos = state.db.repos().unwrap_or_default();
    page(
        StatusCode::OK,
        html::admin(
            &layout(&state, &viewer),
            &repos,
            csrf,
            state.github.enabled(),
        ),
    )
}

async fn admin_sync(
    State(state): State<AppState>,
    viewer: Viewer,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !viewer.admin || !check_csrf(&viewer, &form) {
        return message(
            &state,
            &viewer,
            StatusCode::FORBIDDEN,
            "Not allowed",
            "That form expired. Try again.",
        );
    }
    let (cfg, github, db) = (state.cfg.clone(), state.github.clone(), state.db.clone());
    match tokio::task::spawn_blocking(move || sync_installations(&cfg, &github, &db)).await {
        Ok(Ok(n)) => {
            info!("Synced installations: {n} repositories");
            Redirect::to("/admin").into_response()
        }
        Ok(Err(err)) => {
            warn!("Failed to sync installations: {err:#}");
            message(
                &state,
                &viewer,
                StatusCode::BAD_GATEWAY,
                "Sync failed",
                &format!("{err:#}"),
            )
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

// --- Accounts

#[derive(Deserialize)]
struct NextQuery {
    next: Option<String>,
}

async fn login(
    State(state): State<AppState>,
    viewer: Viewer,
    Query(q): Query<NextQuery>,
) -> Response {
    if viewer.user.is_some() {
        return Redirect::to(safe_next(q.next.as_deref())).into_response();
    }
    page(
        StatusCode::OK,
        html::login(
            &layout(&state, &viewer),
            false,
            safe_next(q.next.as_deref()),
        ),
    )
}

async fn register(State(state): State<AppState>, viewer: Viewer) -> Response {
    if viewer.user.is_some() {
        return Redirect::to("/account").into_response();
    }
    page(
        StatusCode::OK,
        html::login(&layout(&state, &viewer), true, "/account"),
    )
}

async fn github_start(
    State(state): State<AppState>,
    viewer: Viewer,
    Query(q): Query<NextQuery>,
) -> Response {
    let Some(oauth) = &state.oauth else {
        return message(
            &state,
            &viewer,
            StatusCode::NOT_FOUND,
            "Not available",
            "Signing in isn't set up.",
        );
    };
    let login_state = super::db::random_token();
    let jar = CookieJar::new()
        .add(state.cookie(STATE_COOKIE, login_state.clone(), 600))
        .add(state.cookie(NEXT_COOKIE, safe_next(q.next.as_deref()).to_string(), 600));
    (jar, Redirect::to(&oauth.authorize_url(&login_state))).into_response()
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
    error_description: Option<String>,
}

async fn github_callback(
    State(state): State<AppState>,
    viewer: Viewer,
    jar: CookieJar,
    Query(q): Query<Callback>,
) -> Response {
    let fail = |text: &str| {
        message(
            &state,
            &viewer,
            StatusCode::BAD_REQUEST,
            "Sign-in failed",
            text,
        )
    };
    let Some(oauth) = state.oauth.clone() else {
        return fail("Signing in isn't set up.");
    };
    if let Some(reason) = &q.error_description {
        return fail(reason);
    }
    // The state must come back unchanged: otherwise someone else started this login
    let expected = jar.get(STATE_COOKIE).map(|c| c.value().to_string());
    let (Some(code), Some(got), Some(expected)) = (q.code, q.state, expected) else {
        return fail("The sign-in link expired or was already used. Try again.");
    };
    if !same_secret(&got, &expected) {
        return fail("The sign-in link expired or was already used. Try again.");
    }
    let next = jar
        .get(NEXT_COOKIE)
        .map(|c| safe_next(Some(c.value())).to_string())
        .unwrap_or_else(|| "/".into());

    let profile = match tokio::task::spawn_blocking(move || oauth.profile(&code)).await {
        Ok(Ok(profile)) => profile,
        Ok(Err(err)) => {
            warn!("GitHub login failed: {err:#}");
            return fail("GitHub didn't confirm the sign-in. Try again.");
        }
        Err(err) => {
            warn!("GitHub login panicked: {err}");
            return fail("Something went wrong. Try again.");
        }
    };

    let t = now() as i64;
    let session = state
        .db
        .upsert_github_user(&profile, t)
        .and_then(|user| state.db.create_session(user.id, t, SESSION_TTL));
    match session {
        Ok(session) => {
            info!("{} signed in", profile.login);
            let jar = jar
                .remove(state.removal(STATE_COOKIE))
                .remove(state.removal(NEXT_COOKIE))
                .add(state.cookie(SESSION_COOKIE, session.token, SESSION_TTL));
            (jar, Redirect::to(&next)).into_response()
        }
        Err(err) => {
            warn!("Failed to create the session: {err:#}");
            fail("Something went wrong. Try again.")
        }
    }
}

#[derive(Deserialize)]
struct CsrfForm {
    csrf: String,
    confirm: Option<String>,
}

/// Forms that change something must carry the session's CSRF token.
fn check_csrf(viewer: &Viewer, form: &CsrfForm) -> bool {
    viewer
        .csrf
        .as_deref()
        .is_some_and(|csrf| same_secret(csrf, &form.csrf))
}

async fn logout(
    State(state): State<AppState>,
    viewer: Viewer,
    jar: CookieJar,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !check_csrf(&viewer, &form) {
        return message(
            &state,
            &viewer,
            StatusCode::FORBIDDEN,
            "Not allowed",
            "That form expired. Try again.",
        );
    }
    if let Some(token) = jar.get(SESSION_COOKIE).map(|c| c.value().to_string())
        && let Err(err) = state.db.delete_session(&token)
    {
        warn!("Failed to end the session: {err:#}");
    }
    (jar.remove(state.removal(SESSION_COOKIE)), Redirect::to("/")).into_response()
}

async fn account(State(state): State<AppState>, viewer: Viewer) -> Response {
    let (Some(user), Some(csrf)) = (&viewer.user, &viewer.csrf) else {
        return Redirect::to("/login?next=/account").into_response();
    };
    let sessions = state.db.count_sessions(user.id, now() as i64).unwrap_or(1);
    let repos: Vec<_> = state
        .db
        .repos()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.requested_by == Some(user.github_id))
        .collect();
    page(
        StatusCode::OK,
        html::account(
            &layout(&state, &viewer),
            user,
            csrf,
            sessions,
            &repos,
            state.github.install_url().as_deref(),
        ),
    )
}

async fn revoke_sessions(
    State(state): State<AppState>,
    viewer: Viewer,
    jar: CookieJar,
    Form(form): Form<CsrfForm>,
) -> Response {
    let Some(user) = viewer.user.as_ref().filter(|_| check_csrf(&viewer, &form)) else {
        return message(
            &state,
            &viewer,
            StatusCode::FORBIDDEN,
            "Not allowed",
            "That form expired. Try again.",
        );
    };
    match state.db.delete_user_sessions(user.id) {
        Ok(n) => info!("{} signed out of {n} sessions", user.login),
        Err(err) => warn!("Failed to end sessions: {err:#}"),
    }
    (jar.remove(state.removal(SESSION_COOKIE)), Redirect::to("/")).into_response()
}

async fn delete_account(
    State(state): State<AppState>,
    viewer: Viewer,
    jar: CookieJar,
    Form(form): Form<CsrfForm>,
) -> Response {
    let Some(user) = viewer.user.as_ref().filter(|_| check_csrf(&viewer, &form)) else {
        return message(
            &state,
            &viewer,
            StatusCode::FORBIDDEN,
            "Not allowed",
            "That form expired. Try again.",
        );
    };
    if form.confirm.as_deref() != Some("yes") {
        return Redirect::to("/account").into_response();
    }
    if let Err(err) = state.db.delete_user(user.id) {
        warn!("Failed to delete {}: {err:#}", user.login);
        return message(
            &state,
            &viewer,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error",
            "The account couldn't be deleted.",
        );
    }
    info!("{} deleted their account", user.login);
    let gone = Viewer {
        login_enabled: viewer.login_enabled,
        ..Viewer::default()
    };
    (
        jar.remove(state.removal(SESSION_COOKIE)),
        message(
            &state,
            &gone,
            StatusCode::OK,
            "Account deleted",
            "Your LSTR account is gone.",
        ),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::db::GitHubProfile;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt as _;

    struct Env {
        _dir: tempdir::TempDir,
        state: AppState,
    }

    fn env() -> Env {
        let dir = tempdir::TempDir::new("lstr-web").unwrap();
        let cfg = Config {
            listen: String::new(),
            state_dir: dir.path().to_path_buf(),
            secret: b"hook".to_vec(),
            app: None,
            admins: vec!["Boss".into()],
            skip_branches: vec!["release-please--branches--*".into()],
            urls: Default::default(),
            jobs: 1,
            public_url: Some("https://lstr.test".into()),
            oauth: Some(("client".into(), "shh".into())),
        };
        let state = AppState {
            oauth: Some(Arc::new(OAuth::new(
                "client".into(),
                "shh".into(),
                "https://lstr.test",
                Default::default(),
            ))),
            cfg: Arc::new(cfg),
            queue: Queue::new(dir.path().to_path_buf()),
            db: Arc::new(Db::in_memory().unwrap()),
            github: Arc::new(GitHub::new(None, Default::default())),
        };
        Env { _dir: dir, state }
    }

    impl Env {
        /// Signs a user in, returning the session cookie and CSRF token.
        fn sign_in(&self, login: &str) -> (String, String) {
            self.sign_in_as(7, login)
        }

        fn sign_in_as(&self, id: i64, login: &str) -> (String, String) {
            let profile = GitHubProfile {
                id,
                login: login.into(),
                name: None,
                avatar_url: format!("https://avatars.githubusercontent.com/u/{id}?v=4"),
            };
            let t = now() as i64;
            let user = self.state.db.upsert_github_user(&profile, t).unwrap();
            let s = self
                .state
                .db
                .create_session(user.id, t, SESSION_TTL)
                .unwrap();
            (format!("{SESSION_COOKIE}={}", s.token), s.csrf)
        }

        async fn send(&self, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
            let res = router(self.state.clone()).oneshot(req).await.unwrap();
            let (parts, body) = res.into_parts();
            let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            (
                parts.status,
                parts.headers,
                String::from_utf8_lossy(&bytes).into_owned(),
            )
        }

        async fn get(&self, uri: &str, cookie: Option<&str>) -> (StatusCode, HeaderMap, String) {
            let mut req = Request::get(uri);
            if let Some(c) = cookie {
                req = req.header(header::COOKIE, c);
            }
            self.send(req.body(Body::empty()).unwrap()).await
        }

        async fn post(
            &self,
            uri: &str,
            cookie: &str,
            form: &str,
        ) -> (StatusCode, HeaderMap, String) {
            let req = Request::post(uri)
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form.to_string()))
                .unwrap();
            self.send(req).await
        }
    }

    impl Env {
        /// Sends a webhook signed with the app's secret.
        async fn hook(&self, event: &str, body: serde_json::Value) -> (StatusCode, String) {
            use hmac::{Hmac, KeyInit, Mac};
            let body = body.to_string();
            let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"hook").unwrap();
            mac.update(body.as_bytes());
            let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
            let req = Request::post("/webhook")
                .header("X-GitHub-Event", event)
                .header("X-Hub-Signature-256", sig)
                .body(Body::from(body))
                .unwrap();
            let (status, _, body) = self.send(req).await;
            (status, body)
        }
    }

    fn installed(sender_id: i64, sender: &str) -> serde_json::Value {
        serde_json::json!({
            "action": "created",
            "installation": {"id": 10, "account": {"id": sender_id, "login": sender, "type": "User"}},
            "sender": {"id": sender_id, "login": sender},
            "repositories": [{"id": 1, "full_name": format!("{sender}/flake"), "private": false}],
        })
    }

    fn pushed(owner: &str, branch: &str) -> serde_json::Value {
        serde_json::json!({
            "ref": format!("refs/heads/{branch}"), "before": "aaa", "after": "bbb",
            "repository": {"id": 1, "full_name": format!("{owner}/flake"), "private": false, "default_branch": "main"},
        })
    }

    #[tokio::test]
    async fn repositories_need_approval() {
        let e = env();
        let (owner, owner_csrf) = e.sign_in_as(5, "me");
        let (other, other_csrf) = e.sign_in_as(6, "stranger");
        let (boss, boss_csrf) = e.sign_in_as(1, "boss");

        // Installing the app adds the repository, pending
        assert_eq!(
            e.hook("installation", installed(5, "me")).await.0,
            StatusCode::OK
        );
        let (status, body) = e.hook("push", pushed("me", "main")).await;
        assert_eq!(
            (status, body.trim()),
            (StatusCode::OK, "repository not enabled")
        );

        // Only its owner and admins see it before approval
        assert_eq!(
            e.get("/repos/me/flake", None).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            e.get("/repos/me/flake", Some(&other)).await.0,
            StatusCode::NOT_FOUND
        );
        let (status, _, body) = e.get("/repos/me/flake", Some(&owner)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Waiting for an admin"));
        assert!(!body.contains("value=\"approve\""), "owners can't approve");
        assert!(
            e.get("/account", Some(&owner))
                .await
                .2
                .contains("href=\"/repos/me/flake\"")
        );
        assert!(!e.get("/repos", None).await.2.contains("me/flake"));

        // The owner can't approve it, nor can strangers do anything
        let (status, _, _) = e
            .post(
                "/repos/me/flake",
                &owner,
                &format!("csrf={owner_csrf}&action=approve"),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _, _) = e
            .post(
                "/repos/me/flake",
                &other,
                &format!("csrf={other_csrf}&action=pause"),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // Admins (case-insensitive) see the admin page and approve it
        assert_eq!(e.get("/admin", Some(&owner)).await.0, StatusCode::NOT_FOUND);
        let (_, _, body) = e.get("/admin", Some(&boss)).await;
        assert!(body.contains("Waiting for approval") && body.contains("me/flake"));
        assert!(e.get("/", Some(&boss)).await.2.contains("href=\"/admin\""));
        let (status, _, _) = e
            .post("/repos/me/flake", &boss, "csrf=forged&action=approve")
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, headers, _) = e
            .post(
                "/repos/me/flake",
                &boss,
                &format!("csrf={boss_csrf}&action=approve"),
            )
            .await;
        assert_eq!(
            (status, location(&headers)),
            (StatusCode::SEE_OTHER, "/repos/me/flake")
        );
        assert!(e.get("/repos", None).await.2.contains("me/flake"));

        // Now pushes to the default branch build, others don't
        let (status, body) = e.hook("push", pushed("me", "main")).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let job = e.state.queue.snapshot()[0].clone();
        assert_eq!((job.repo_id, job.repo.as_str()), (1, "me/flake"));
        assert_eq!(
            e.hook("push", pushed("me", "dev")).await.1.trim(),
            "other branch"
        );

        // The owner picks another branch
        let (status, _, _) = e
            .post(
                "/repos/me/flake",
                &owner,
                &format!("csrf={owner_csrf}&action=branch&branch=..%2Fx"),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        e.post(
            "/repos/me/flake",
            &owner,
            &format!("csrf={owner_csrf}&action=branch&branch=dev"),
        )
        .await;
        assert_eq!(
            e.hook("push", pushed("me", "dev")).await.0,
            StatusCode::ACCEPTED
        );
        assert_eq!(
            e.hook("push", pushed("me", "main")).await.1.trim(),
            "other branch"
        );

        // Paused repositories don't build
        e.post(
            "/repos/me/flake",
            &owner,
            &format!("csrf={owner_csrf}&action=pause"),
        )
        .await;
        assert_eq!(
            e.hook("push", pushed("me", "dev")).await.1.trim(),
            "repository not enabled"
        );
        assert!(
            e.get("/repos/me/flake", None)
                .await
                .2
                .contains("Builds are paused")
        );
        e.post(
            "/repos/me/flake",
            &owner,
            &format!("csrf={owner_csrf}&action=resume"),
        )
        .await;

        // Renamed on GitHub: followed by id
        let (status, _) = e.hook("push", pushed("me2", "dev")).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(e.get("/repos/me2/flake", None).await.0, StatusCode::OK);

        // Removing needs the confirmation
        e.post(
            "/repos/me2/flake",
            &owner,
            &format!("csrf={owner_csrf}&action=remove"),
        )
        .await;
        assert_eq!(e.get("/repos/me2/flake", None).await.0, StatusCode::OK);
        let (status, headers, _) = e
            .post(
                "/repos/me2/flake",
                &owner,
                &format!("csrf={owner_csrf}&action=remove&confirm=yes"),
            )
            .await;
        assert_eq!(
            (status, location(&headers)),
            (StatusCode::SEE_OTHER, "/account")
        );
        assert_eq!(
            e.get("/repos/me2/flake", None).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            e.hook("push", pushed("me2", "dev")).await.1.trim(),
            "unknown repository"
        );
    }

    #[tokio::test]
    async fn admins_repos_and_uninstalls() {
        let e = env();
        // An admin's own repositories skip the review
        e.hook("installation", installed(1, "boss")).await;
        assert_eq!(
            e.hook("push", pushed("boss", "main")).await.0,
            StatusCode::ACCEPTED
        );

        // Removing the app from the repository stops builds
        let removed = serde_json::json!({
            "action": "removed",
            "installation": {"id": 10, "account": {"id": 1, "login": "boss"}},
            "sender": {"id": 1, "login": "boss"},
            "repositories_added": [],
            "repositories_removed": [{"id": 1, "full_name": "boss/flake"}],
        });
        e.hook("installation_repositories", removed).await;
        assert_eq!(
            e.hook("push", pushed("boss", "main")).await.1.trim(),
            "repository not enabled"
        );
        assert!(
            e.get("/repos/boss/flake", None)
                .await
                .2
                .contains("app was removed")
        );

        // Forks' PRs are never built
        let pr = serde_json::json!({
            "action": "opened",
            "repository": {"id": 1, "full_name": "boss/flake"},
            "pull_request": {"number": 1, "base": {"sha": "a"}, "head": {"sha": "b", "repo": {"id": 2, "full_name": "evil/flake"}}},
        });
        assert_eq!(e.hook("pull_request", pr).await.1.trim(), "ignored");

        // Private repositories can't be approved
        let mut private = installed(5, "me");
        private["repositories"][0] =
            serde_json::json!({"id": 3, "full_name": "me/secret", "private": true});
        e.hook("installation", private).await;
        let (boss, csrf) = e.sign_in_as(1, "boss");
        assert!(
            e.get("/repos/me/secret", Some(&boss))
                .await
                .2
                .contains("Private repositories")
        );
        let (status, _, _) = e
            .post(
                "/repos/me/secret",
                &boss,
                &format!("csrf={csrf}&action=approve"),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[test]
    fn branches() {
        for ok in ["main", "release/1.0", "feat-x_y"] {
            assert!(valid_branch(ok), "{ok}");
        }
        for bad in ["", "../x", "-x", "a b", "a//b", "x/", "<b>", "x.lock."] {
            assert!(!valid_branch(bad), "{bad}");
        }
    }

    fn location(h: &HeaderMap) -> &str {
        h.get(header::LOCATION).unwrap().to_str().unwrap()
    }

    #[tokio::test]
    async fn logged_out_menu() {
        let e = env();
        let (status, headers, body) = e.get("/", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<h1><a href=\"/\">LSTR</a></h1>"));
        for item in [
            "Sign in",
            "href=\"/login\"",
            "href=\"/register\"",
            "Continue with GitHub",
        ] {
            assert!(body.contains(item), "missing {item}");
        }
        assert!(
            headers[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("default-src 'none'")
        );

        // The account page needs a login
        let (status, headers, _) = e.get("/account", None).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location(&headers), "/login?next=/account");
        let (_, _, body) = e.get("/login?next=/account", None).await;
        assert!(body.contains("/auth/github?next=%2Faccount"));
    }

    #[tokio::test]
    async fn logged_in_menu_and_account() {
        let e = env();
        let (cookie, csrf) = e.sign_in("<b>me</b>");
        let (_, _, body) = e.get("/", Some(&cookie)).await;
        assert!(body.contains("Signed in as <strong>&lt;b&gt;me&lt;/b&gt;</strong>"));
        assert!(!body.contains("<b>me</b>"), "login must be escaped");
        assert!(body.contains(&format!("name=\"csrf\" value=\"{csrf}\"")));
        assert!(body.contains("u/7?v=4&amp;s=48"));

        let (status, _, body) = e.get("/account", Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Sign out everywhere") && body.contains("1 device"));

        // Logged in people skip the login page
        let (status, headers, _) = e.get("/login?next=/jobs/1", Some(&cookie)).await;
        assert_eq!(
            (status, location(&headers)),
            (StatusCode::SEE_OTHER, "/jobs/1")
        );
    }

    #[tokio::test]
    async fn logout_needs_csrf() {
        let e = env();
        let (cookie, csrf) = e.sign_in("me");

        let (status, _, _) = e.post("/logout", &cookie, "csrf=forged").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(e.get("/", Some(&cookie)).await.2.contains("Signed in as"));

        let (status, headers, _) = e.post("/logout", &cookie, &format!("csrf={csrf}")).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let set = headers[header::SET_COOKIE].to_str().unwrap();
        assert!(set.starts_with(&format!("{SESSION_COOKIE}=;")), "{set}");
        // The session is gone on the server too, not just in the browser
        assert!(!e.get("/", Some(&cookie)).await.2.contains("Signed in as"));
    }

    #[tokio::test]
    async fn sign_out_everywhere_and_delete() {
        let e = env();
        let (a, csrf) = e.sign_in("me");
        let (b, _) = e.sign_in("me");

        e.post("/account/sessions/revoke", &a, &format!("csrf={csrf}"))
            .await;
        assert!(
            !e.get("/", Some(&b)).await.2.contains("Signed in as"),
            "other device signed out"
        );

        let (c, csrf) = e.sign_in("me");
        // Without the confirmation box, nothing happens
        e.post("/account/delete", &c, &format!("csrf={csrf}")).await;
        assert!(e.get("/", Some(&c)).await.2.contains("Signed in as"));
        let (_, _, body) = e
            .post("/account/delete", &c, &format!("csrf={csrf}&confirm=yes"))
            .await;
        assert!(body.contains("Account deleted"));
        assert!(!e.get("/", Some(&c)).await.2.contains("Signed in as"));
    }

    #[tokio::test]
    async fn github_login_start_and_bad_callbacks() {
        let e = env();
        let (status, headers, _) = e.get("/auth/github?next=/jobs/3", None).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let to = location(&headers);
        assert!(to.starts_with("https://github.com/login/oauth/authorize?client_id=client&"));
        assert!(to.contains("redirect_uri=https%3A%2F%2Flstr.test%2Fauth%2Fgithub%2Fcallback"));

        let cookies: Vec<_> = headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect();
        let state_cookie = cookies
            .iter()
            .find(|c| c.starts_with(STATE_COOKIE))
            .unwrap();
        for flag in ["HttpOnly", "Secure", "SameSite=Lax"] {
            assert!(state_cookie.contains(flag), "{state_cookie}");
        }
        let login_state = state_cookie
            .split(';')
            .next()
            .unwrap()
            .split('=')
            .nth(1)
            .unwrap();
        assert!(to.contains(&format!("state={login_state}")));

        // A callback without the matching state cookie is refused before GitHub is called
        let (status, _, body) = e
            .get(
                &format!("/auth/github/callback?code=c&state={login_state}"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("Sign-in failed"));
        let (status, _, _) = e
            .get(
                "/auth/github/callback?code=c&state=forged",
                Some(&format!("{STATE_COOKIE}={login_state}")),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (_, _, body) = e
            .get(
                "/auth/github/callback?error=access_denied&error_description=You+said+no",
                None,
            )
            .await;
        assert!(body.contains("You said no"));
    }

    #[tokio::test]
    async fn pages_and_webhook() {
        let e = env();
        assert_eq!(e.get("/nope", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(e.get("/jobs/123", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(e.get("/jobs.json", None).await.2.trim(), "[]");

        let req = Request::post("/webhook")
            .header("X-GitHub-Event", "ping")
            .header("X-Hub-Signature-256", "sha256=00")
            .body(Body::from("{}"))
            .unwrap();
        assert_eq!(e.send(req).await.0, StatusCode::UNAUTHORIZED);
    }
}
