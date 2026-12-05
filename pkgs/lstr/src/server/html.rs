//! Plain HTML pages, no JavaScript.

use std::fmt::Write as _;

use super::{
    auth::Viewer,
    db::{Repo, RepoState, User},
    queue::{Job, JobState, TargetState, now},
};

/// What every page needs: who's looking.
pub struct Layout<'a> {
    pub viewer: &'a Viewer,
}

const STYLE: &str = r#"
:root {
  --fg: #111; --bg: #fff; --muted: #666; --line: #ddd; --link: #2a5db0; --code: #f4f4f4;
  --ok: #1a7f37; --bad: #c62828; --run: #b26a00;
}
@media (prefers-color-scheme: dark) {
  :root {
    --fg: #ddd; --bg: #181818; --muted: #999; --line: #333; --link: #7aa6e8; --code: #222;
    --ok: #57c66b; --bad: #ef6b6b; --run: #e0a640;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0 auto; max-width: 64rem; padding: 1rem;
  font: 15px/1.5 system-ui, sans-serif; color: var(--fg); background: var(--bg);
}
header { display: flex; align-items: center; gap: 1rem; flex-wrap: wrap;
  border-bottom: 1px solid var(--line); margin-bottom: 1rem; }
header .menu { margin-left: auto; }
header nav { display: flex; gap: 1rem; }
header h1 { font-size: 1.25rem; margin: 0.5rem 0; }
header h1 a { color: var(--fg); text-decoration: none; }
a { color: var(--link); }
h2 { font-size: 1.1rem; margin: 1.5rem 0 0.5rem; }
.muted { color: var(--muted); }
code, pre { font-family: ui-monospace, monospace; font-size: 0.9em; }
pre { background: var(--code); padding: 0.75rem; overflow-x: auto; white-space: pre-wrap; }
.table-wrap { overflow-x: auto; }
table { border-collapse: collapse; width: 100%; }
th, td { text-align: left; padding: 0.35rem 0.75rem 0.35rem 0; border-bottom: 1px solid var(--line);
  white-space: nowrap; }
th { font-weight: 600; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 0.25rem 1rem; margin: 0; }
dt { color: var(--muted); }
dd { margin: 0; }
.state { font-weight: 600; }
.success, .unchanged { color: var(--ok); }
.failure, .error, .interrupted { color: var(--bad); }
.running, .building, .queued, .pending { color: var(--run); }
.superseded, .paused, .uninstalled, .rejected, .private { color: var(--muted); }
.active { color: var(--ok); }
.unchanged { font-weight: normal; }
.avatar { border-radius: 50%; vertical-align: middle; }
.menu { position: relative; }
.menu summary { cursor: pointer; list-style: none; display: flex; align-items: center; gap: 0.4rem;
  padding: 0.25rem 0; }
.menu summary::-webkit-details-marker { display: none; }
.menu summary::after { content: "▾"; color: var(--muted); }
.menu > div { position: absolute; right: 0; top: 100%; z-index: 1; min-width: 13rem;
  padding: 0.25rem 0; background: var(--bg); border: 1px solid var(--line); }
.menu > div > a, .menu > div button { display: block; width: 100%; padding: 0.35rem 0.75rem;
  text-align: left; color: var(--fg); text-decoration: none; background: none; border: 0;
  font: inherit; cursor: pointer; }
.menu > div > a:hover, .menu > div button:hover { background: var(--code); }
.menu .who { margin: 0; padding: 0.35rem 0.75rem; color: var(--muted); }
.menu hr { border: 0; border-top: 1px solid var(--line); margin: 0.25rem 0; }
.button { display: inline-block; padding: 0.4rem 0.9rem; border: 1px solid var(--line);
  background: var(--code); color: var(--fg); text-decoration: none; font: inherit; cursor: pointer; }
.danger { color: var(--bad); }
.profile { display: flex; gap: 1rem; align-items: center; }
.profile p { margin: 0; }
form.inline { display: inline; }
.actions { display: flex; gap: 0.5rem; flex-wrap: wrap; align-items: center; margin: 0.5rem 0; }
.actions form { margin: 0; }
input[type=text] { font: inherit; padding: 0.35rem 0.5rem; border: 1px solid var(--line);
  background: var(--bg); color: var(--fg); }
"#;

/// Escapes text for HTML content and attribute values.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The user dropdown, top right.
fn user_menu(viewer: &Viewer) -> String {
    match (&viewer.user, &viewer.csrf) {
        (Some(user), Some(csrf)) => format!(
            r#"<details class="menu">
<summary><img class="avatar" src="{avatar}" alt="" width="24" height="24"> {login}</summary>
<div>
<p class="who">Signed in as <strong>{login}</strong></p>
<hr>
<a href="/account">Account</a>
{admin}<form method="post" action="/logout"><input type="hidden" name="csrf" value="{csrf}"><button type="submit">Log out</button></form>
</div>
</details>"#,
            avatar = escape(&avatar(&user.avatar_url, 48)),
            login = escape(&user.login),
            csrf = escape(csrf),
            admin = if viewer.admin {
                "<a href=\"/admin\">Admin</a>\n"
            } else {
                ""
            },
        ),
        _ if viewer.login_enabled => r#"<details class="menu">
<summary>Sign in</summary>
<div>
<a href="/login">Log in</a>
<a href="/register">Register</a>
<hr>
<a href="/auth/github">Continue with GitHub</a>
</div>
</details>"#
            .to_string(),
        _ => String::new(),
    }
}

/// GitHub serves avatars at any size with `s=`.
fn avatar(url: &str, size: u32) -> String {
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}s={size}")
}

fn page(title: &str, layout: &Layout, refresh: bool, body: &str) -> String {
    let refresh = if refresh {
        // Live updates without JavaScript
        r#"<meta http-equiv="refresh" content="10">"#
    } else {
        ""
    };
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
{refresh}
<title>{title}</title>
<style>{STYLE}</style>
</head>
<body>
<header>
<h1><a href="/">LSTR</a></h1>
<nav><a href="/">Jobs</a><a href="/repos">Repositories</a></nav>
{menu}
</header>
<main>
{body}
</main>
</body>
</html>
"#,
        title = escape(title),
        menu = user_menu(layout.viewer),
    )
}

fn state_label(state: JobState) -> &'static str {
    match state {
        JobState::Queued => "queued",
        JobState::Running => "running",
        JobState::Success => "success",
        JobState::Failure => "failure",
        JobState::Error => "error",
        JobState::Superseded => "superseded",
    }
}

fn target_label(state: TargetState) -> &'static str {
    match state {
        TargetState::Pending => "pending",
        TargetState::Unchanged => "unchanged",
        TargetState::Building => "building",
        TargetState::Success => "success",
        TargetState::Failure => "failure",
        TargetState::Interrupted => "interrupted",
    }
}

fn badge(label: &str) -> String {
    format!(r#"<span class="state {label}">{label}</span>"#)
}

/// `2026-12-05 14:03 UTC` from Unix seconds.
pub fn datetime(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Civil-from-days, Howard Hinnant's algorithm
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60
    )
}

/// `1h 2m`, `3m 4s` or `5s`.
pub fn duration(secs: u64) -> String {
    match secs {
        s if s >= 3600 => format!("{}h {}m", s / 3600, s % 3600 / 60),
        s if s >= 60 => format!("{}m {}s", s / 60, s % 60),
        s => format!("{s}s"),
    }
}

/// How long a job took, or has been running for.
fn job_duration(job: &Job) -> String {
    match (job.started, job.finished) {
        (Some(start), Some(end)) => duration(end.saturating_sub(start)),
        (Some(start), None) if job.state == JobState::Running => {
            format!("{} so far", duration(now().saturating_sub(start)))
        }
        _ => String::new(),
    }
}

fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}

fn commit_link(repo: &str, sha: &str) -> String {
    if repo.is_empty() {
        return format!("<code>{}</code>", escape(short(sha)));
    }
    format!(
        r#"<a href="https://github.com/{}/commit/{}"><code>{}</code></a>"#,
        escape(repo),
        escape(sha),
        escape(short(sha))
    )
}

fn source(repo: &str, job: &Job) -> String {
    match job.pr {
        Some(pr) if repo.is_empty() => format!("PR #{pr}"),
        Some(pr) => format!(
            r#"<a href="https://github.com/{}/pull/{pr}">PR #{pr}</a>"#,
            escape(repo)
        ),
        None => "push".to_string(),
    }
}

/// Counts targets per state, e.g. "3 built · 1 failed · 20 unchanged".
fn summary(job: &Job) -> String {
    let count = |s: TargetState| job.targets.iter().filter(|t| t.state == s).count();
    [
        (count(TargetState::Success), "built"),
        (count(TargetState::Failure), "failed"),
        (count(TargetState::Interrupted), "interrupted"),
        (
            count(TargetState::Building) + count(TargetState::Pending),
            "to do",
        ),
        (count(TargetState::Unchanged), "unchanged"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, label)| format!("{n} {label}"))
    .collect::<Vec<_>>()
    .join(" · ")
}

/// LSTR's page for a repository.
fn repo_link(name: &str) -> String {
    if name.is_empty() {
        return r#"<span class="muted">—</span>"#.into();
    }
    format!(r#"<a href="/repos/{name}">{name}</a>"#, name = escape(name))
}

/// A table of jobs, with their repository unless they're all from one.
fn jobs_table(jobs: &[Job], with_repo: bool) -> String {
    let mut out = format!(
        "<div class=\"table-wrap\"><table>\n<thead><tr><th>Job</th>{}<th>State</th><th>Source</th>\
         <th>Commit</th><th>Targets</th><th>Started</th><th>Took</th></tr></thead>\n<tbody>\n",
        if with_repo { "<th>Repository</th>" } else { "" }
    );
    for job in jobs {
        let repo = if with_repo {
            format!("<td>{}</td>", repo_link(&job.repo))
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            r#"<tr><td><a href="/jobs/{id}">#{id}</a></td>{repo}<td>{state}</td><td>{source}</td><td>{commit}</td><td>{summary}</td><td>{created}</td><td>{took}</td></tr>"#,
            id = job.id,
            state = badge(state_label(job.state)),
            source = source(&job.repo, job),
            commit = commit_link(&job.repo, &job.head),
            summary = escape(&summary(job)),
            created = datetime(job.started.unwrap_or(job.created)),
            took = escape(&job_duration(job)),
        );
    }
    out.push_str("</tbody>\n</table></div>\n");
    out
}

pub fn index(layout: &Layout, jobs: &[Job]) -> String {
    let mut body = String::from("<h2>Jobs</h2>\n");
    if jobs.is_empty() {
        body.push_str(
            r#"<p class="muted">No jobs yet. They appear here when GitHub sends a webhook for one of the <a href="/repos">repositories</a>.</p>"#,
        );
        return page("LSTR", layout, false, &body);
    }
    body.push_str(&jobs_table(jobs, true));
    let active = jobs.iter().any(|j| j.state.is_active());
    page("LSTR", layout, active, &body)
}

pub fn job(layout: &Layout, job: &Job) -> String {
    let repo = job.repo.as_str();
    let mut body = String::new();
    let _ = write!(
        body,
        r#"<h2>Job #{id} {state}</h2>
<dl>
<dt>Repository</dt><dd>{repo_link}</dd>
<dt>Source</dt><dd>{source}</dd>
<dt>Base</dt><dd>{base}</dd>
<dt>Head</dt><dd>{head}</dd>
<dt>Queued</dt><dd>{created}</dd>
"#,
        id = job.id,
        state = badge(state_label(job.state)),
        repo_link = repo_link(repo),
        source = source(repo, job),
        base = commit_link(repo, &job.base),
        head = commit_link(repo, &job.head),
        created = datetime(job.created),
    );
    if let Some(started) = job.started {
        let _ = writeln!(body, "<dt>Started</dt><dd>{}</dd>", datetime(started));
    }
    if let Some(retry) = job.retried_as {
        let _ = writeln!(
            body,
            r#"<dt>Retried as</dt><dd><a href="/jobs/{retry}">#{retry}</a></dd>"#
        );
    }
    let took = job_duration(job);
    if !took.is_empty() {
        let _ = writeln!(body, "<dt>Took</dt><dd>{}</dd>", escape(&took));
    }
    body.push_str("</dl>\n");

    if let Some(message) = &job.message
        && job.state == JobState::Error
    {
        let _ = writeln!(body, "<h2>Error</h2>\n<pre>{}</pre>", escape(message));
    }

    body.push_str("<h2>Targets</h2>\n");
    if job.targets.is_empty() {
        body.push_str(r#"<p class="muted">Not evaluated yet.</p>"#);
    } else {
        // Failures first, then what's in progress, then the rest
        let mut targets: Vec<_> = job.targets.iter().collect();
        targets.sort_by_key(|t| match t.state {
            TargetState::Failure | TargetState::Interrupted => 0,
            TargetState::Building => 1,
            TargetState::Pending => 2,
            TargetState::Success => 3,
            TargetState::Unchanged => 4,
        });
        body.push_str(
            "<div class=\"table-wrap\"><table>\n<thead><tr><th>Target</th><th>State</th><th>Log</th></tr></thead>\n<tbody>\n",
        );
        for t in targets {
            let log = match &t.log {
                Some(name) => format!(r#"<a href="/jobs/{}/{}">log</a>"#, job.id, escape(name)),
                None => String::new(),
            };
            let _ = writeln!(
                body,
                "<tr><td><code>{}</code></td><td>{}</td><td>{log}</td></tr>",
                escape(&t.id),
                badge(target_label(t.state)),
            );
        }
        body.push_str("</tbody>\n</table></div>\n");
    }

    page(
        &format!("Job #{} · LSTR", job.id),
        layout,
        job.state.is_active(),
        &body,
    )
}

pub fn not_found(layout: &Layout) -> String {
    message(layout, "Not found", "There's nothing here.")
}

/// A page with a title and one line of text, e.g. for errors.
pub fn message(layout: &Layout, title: &str, text: &str) -> String {
    page(
        &format!("{title} · LSTR"),
        layout,
        false,
        &format!(
            r#"<h2>{}</h2>
<p>{}</p>
<p><a href="/">Back to the jobs</a></p>"#,
            escape(title),
            escape(text)
        ),
    )
}

/// The log in and register pages: both go through GitHub.
pub fn login(layout: &Layout, register: bool, next: &str) -> String {
    let (title, intro) = if register {
        (
            "Register",
            "LSTR accounts use GitHub: your first sign-in creates your account. \
             LSTR only reads your public profile.",
        )
    } else {
        ("Log in", "Sign in with your GitHub account.")
    };
    let body = if layout.viewer.login_enabled {
        format!(
            r#"<h2>{title}</h2>
<p>{intro}</p>
<p><a class="button" href="/auth/github?next={next}">Continue with GitHub</a></p>
<p class="muted">{other}</p>"#,
            next = escape(&super::auth::encode(next)),
            other = if register {
                r#"Already registered? <a href="/login">Log in</a>."#
            } else {
                r#"No account yet? <a href="/register">Register</a>, it's the same button."#
            },
        )
    } else {
        format!(
            r#"<h2>{title}</h2>
<p class="muted">Signing in isn't set up on this LSTR instance.</p>"#
        )
    };
    page(&format!("{title} · LSTR"), layout, false, &body)
}

pub fn account(
    layout: &Layout,
    user: &User,
    csrf: &str,
    sessions: i64,
    repos: &[Repo],
    install_url: Option<&str>,
) -> String {
    let name = user.name.as_deref().unwrap_or(&user.login);
    let body = format!(
        r#"<h2>Account</h2>
<div class="profile">
<img class="avatar" src="{avatar}" alt="" width="64" height="64">
<div>
<p><strong>{name}</strong></p>
<p><a href="https://github.com/{login}">@{login}</a> on GitHub</p>
</div>
</div>

<h2>Details</h2>
<dl>
<dt>Member since</dt><dd>{created}</dd>
<dt>Last sign-in</dt><dd>{last_login}</dd>
<dt>Signed in on</dt><dd>{sessions} {devices}</dd>
</dl>
<p class="muted">Your name and picture come from GitHub and update each time you sign in.</p>

<h2>Your repositories</h2>
{repos}
<h2>Sessions</h2>
<form method="post" action="/account/sessions/revoke">
<input type="hidden" name="csrf" value="{csrf}">
<button class="button" type="submit">Sign out everywhere</button>
</form>

<h2>Delete account</h2>
<p>This deletes your LSTR account. You can register again later.</p>
<form method="post" action="/account/delete">
<input type="hidden" name="csrf" value="{csrf}">
<p><label><input type="checkbox" name="confirm" value="yes" required> Sure, delete my LSTR account</label></p>
<button class="button danger" type="submit">Delete account</button>
</form>"#,
        avatar = escape(&avatar(&user.avatar_url, 128)),
        name = escape(name),
        login = escape(&user.login),
        created = datetime(user.created.max(0) as u64),
        last_login = datetime(user.last_login.max(0) as u64),
        devices = if sessions == 1 { "device" } else { "devices" },
        csrf = escape(csrf),
        repos = if repos.is_empty() {
            format!(
                r#"<p class="muted">None yet.</p>
{}"#,
                add_repo(install_url)
            )
        } else {
            format!("{}\n{}", repos_table(repos), add_repo(install_url))
        },
    );
    page("Account · LSTR", layout, false, &body)
}

/// What a repository's state means for its builds.
fn repo_status(repo: &Repo) -> (&'static str, &'static str) {
    if repo.private {
        ("private", "Private repositories aren't supported yet")
    } else if repo.state == RepoState::Pending {
        ("pending", "Waiting for an admin's approval")
    } else if repo.state == RepoState::Rejected {
        ("rejected", "An admin declined to build it")
    } else if repo.installation_id.is_none() {
        ("uninstalled", "The LSTR app was removed from it on GitHub")
    } else if repo.paused {
        ("paused", "Builds are paused")
    } else {
        ("active", "Pushes and pull requests are built")
    }
}

fn repos_table(repos: &[Repo]) -> String {
    let mut out = String::from(
        "<div class=\"table-wrap\"><table>\n<thead><tr><th>Repository</th><th>State</th><th>Branch</th></tr></thead>\n<tbody>\n",
    );
    for repo in repos {
        let (label, _) = repo_status(repo);
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            repo_link(&repo.full_name),
            badge(label),
            branch_label(repo)
        );
    }
    out.push_str("</tbody>\n</table></div>\n");
    out
}

fn branch_label(repo: &Repo) -> String {
    match &repo.branch {
        Some(b) => format!("<code>{}</code>", escape(b)),
        None => r#"<span class="muted">default</span>"#.into(),
    }
}

/// How to add a repository: install the GitHub App on it.
fn add_repo(install_url: Option<&str>) -> String {
    match install_url {
        Some(url) => format!(
            r#"<p><a class="button" href="{}">Add a repository</a></p>
<p class="muted">Install the LSTR app on GitHub and pick your repositories. Each one waits for an admin's approval before its first build.</p>"#,
            escape(url)
        ),
        None => {
            r#"<p class="muted">Adding repositories isn't set up on this LSTR instance.</p>"#.into()
        }
    }
}

/// Repositories LSTR builds, for everyone.
pub fn repos(layout: &Layout, repos: &[Repo], install_url: Option<&str>) -> String {
    let active: Vec<_> = repos
        .iter()
        .filter(|r| r.state == RepoState::Approved && !r.private)
        .cloned()
        .collect();
    let mut body = String::from("<h2>Repositories</h2>\n");
    if active.is_empty() {
        body.push_str(r#"<p class="muted">No repositories yet.</p>"#);
    } else {
        body.push_str(&repos_table(&active));
    }
    body.push_str("<h2>Add yours</h2>\n<p>LSTR builds the NixOS configurations and packages of Nix flakes that changed in each push and pull request, and reports them as commit statuses.</p>\n");
    body.push_str(&add_repo(install_url));
    page("Repositories · LSTR", layout, false, &body)
}

/// What the viewer may do on a repository's page.
pub struct RepoControls<'a> {
    pub csrf: &'a str,
    /// Approve and reject
    pub admin: bool,
}

fn action_button(repo: &Repo, csrf: &str, action: &str, label: &str, class: &str) -> String {
    format!(
        r#"<form method="post" action="/repos/{name}"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="action" value="{action}"><button class="button {class}" type="submit">{label}</button></form>"#,
        name = escape(&repo.full_name),
        csrf = escape(csrf),
    )
}

pub fn repo(layout: &Layout, repo: &Repo, jobs: &[Job], controls: Option<&RepoControls>) -> String {
    let (label, explanation) = repo_status(repo);
    let mut body = format!(
        r#"<h2>{name} {state}</h2>
<p class="muted">{explanation}.</p>
<dl>
<dt>On GitHub</dt><dd><a href="https://github.com/{name}">github.com/{name}</a></dd>
<dt>Pushes built on</dt><dd>{branch}</dd>
<dt>Added</dt><dd>{created}</dd>
</dl>
"#,
        name = escape(&repo.full_name),
        state = badge(label),
        branch = branch_label(repo),
        created = datetime(repo.created.max(0) as u64),
    );

    if let Some(c) = controls {
        body.push_str("<h2>Settings</h2>\n");
        if c.admin && !repo.private && repo.state != RepoState::Approved {
            let _ = writeln!(
                body,
                r#"<p>Building runs this repository's Nix code on LSTR's machines. Only approve repositories you trust.</p>
<div class="actions">{}{}</div>"#,
                action_button(repo, c.csrf, "approve", "Approve", ""),
                if repo.state == RepoState::Pending {
                    action_button(repo, c.csrf, "reject", "Reject", "danger")
                } else {
                    String::new()
                },
            );
        }
        let _ = writeln!(
            body,
            r#"<form method="post" action="/repos/{name}">
<input type="hidden" name="csrf" value="{csrf}">
<input type="hidden" name="action" value="branch">
<p><label>Branch whose pushes are built <input type="text" name="branch" value="{branch}" placeholder="default branch" maxlength="255"></label>
<button class="button" type="submit">Save</button></p>
</form>"#,
            name = escape(&repo.full_name),
            csrf = escape(c.csrf),
            branch = escape(repo.branch.as_deref().unwrap_or_default()),
        );
        let mut actions = String::new();
        if repo.state == RepoState::Approved {
            actions.push_str(&if repo.paused {
                action_button(repo, c.csrf, "resume", "Resume builds", "")
            } else {
                action_button(repo, c.csrf, "pause", "Pause builds", "")
            });
        }
        if c.admin && repo.state == RepoState::Approved {
            actions.push_str(&action_button(
                repo,
                c.csrf,
                "reject",
                "Revoke approval",
                "danger",
            ));
        }
        if !actions.is_empty() {
            let _ = writeln!(body, r#"<div class="actions">{actions}</div>"#);
        }
        let _ = writeln!(
            body,
            r#"<h2>Remove</h2>
<p>LSTR forgets this repository; its past jobs stay. To stop GitHub from sending it again, also remove it from the LSTR app's installation on GitHub.</p>
<form method="post" action="/repos/{name}">
<input type="hidden" name="csrf" value="{csrf}">
<input type="hidden" name="action" value="remove">
<p><label><input type="checkbox" name="confirm" value="yes" required> Sure, remove {name}</label></p>
<button class="button danger" type="submit">Remove repository</button>
</form>"#,
            name = escape(&repo.full_name),
            csrf = escape(c.csrf),
        );
    }

    body.push_str("<h2>Jobs</h2>\n");
    if jobs.is_empty() {
        body.push_str(r#"<p class="muted">No jobs yet.</p>"#);
    } else {
        body.push_str(&jobs_table(jobs, false));
    }
    let active = jobs.iter().any(|j| j.state.is_active());
    page(&format!("{} · LSTR", repo.full_name), layout, active, &body)
}

/// Repositories waiting for approval, and all the others.
pub fn admin(layout: &Layout, repos: &[Repo], csrf: &str, app: bool) -> String {
    let pending: Vec<_> = repos
        .iter()
        .filter(|r| r.state == RepoState::Pending && !r.private)
        .cloned()
        .collect();
    let mut body = String::from("<h2>Waiting for approval</h2>\n");
    if pending.is_empty() {
        body.push_str(r#"<p class="muted">Nothing to review.</p>"#);
    } else {
        body.push_str(r#"<p>Building runs a repository's Nix code on LSTR's machines. Open each one to review and approve it.</p>"#);
        body.push_str(&repos_table(&pending));
    }
    body.push_str("\n<h2>All repositories</h2>\n");
    if repos.is_empty() {
        body.push_str(r#"<p class="muted">None yet.</p>"#);
    } else {
        body.push_str(&repos_table(repos));
    }
    if app {
        let _ = write!(
            body,
            r#"
<h2>GitHub</h2>
<p>LSTR follows installations through webhooks. If it missed some, e.g. while it was down, sync them.</p>
<form method="post" action="/admin/sync"><input type="hidden" name="csrf" value="{}"><button class="button" type="submit">Sync installations</button></form>"#,
            escape(csrf)
        );
    }
    page("Admin · LSTR", layout, false, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::queue::TargetStatus;

    #[test]
    fn escapes() {
        assert_eq!(
            escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(datetime(0), "1970-01-01 00:00 UTC");
        // 2026-12-05 14:03:00 UTC
        assert_eq!(datetime(1_796_479_380), "2026-12-05 14:03 UTC");
        // leap day
        assert_eq!(datetime(1_709_164_800), "2024-02-29 00:00 UTC");
        assert_eq!(duration(5), "5s");
        assert_eq!(duration(125), "2m 5s");
        assert_eq!(duration(3_720), "1h 2m");
    }

    #[test]
    fn job_page_escapes_and_links() {
        let job = Job {
            id: 42,
            repo_id: 1,
            repo: "airone01/flake".into(),
            pr: Some(7),
            base: "a".repeat(40),
            head: "b".repeat(40),
            state: JobState::Error,
            created: 0,
            started: Some(10),
            finished: Some(70),
            message: Some("evaluation failed: <script>".into()),
            retried_as: Some(43),
            targets: vec![TargetStatus {
                id: "packages/x86_64-linux/lstr".into(),
                state: TargetState::Failure,
                log: Some("packages_x86_64-linux_lstr.log".into()),
            }],
        };
        let viewer = Viewer::default();
        let layout = Layout { viewer: &viewer };
        let html = super::job(&layout, &job);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("&lt;script&gt;") && !html.contains("<script>"));
        assert!(html.contains(r#"href="https://github.com/airone01/flake/pull/7""#));
        assert!(html.contains(r#"href="/jobs/42/packages_x86_64-linux_lstr.log""#));
        assert!(html.contains("<dd>1m 0s</dd>"));
        assert!(html.contains(r#"<a href="/jobs/43">#43</a>"#));
        assert!(html.contains(r#"<a href="/repos/airone01/flake">airone01/flake</a>"#));
        // finished jobs don't auto-refresh
        assert!(!html.contains("http-equiv"));
    }
}
