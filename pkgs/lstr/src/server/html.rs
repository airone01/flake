//! Plain HTML pages for the job list and each job, no JavaScript.

use std::fmt::Write as _;

use super::queue::{Job, JobState, TargetState, now};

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
header { display: flex; align-items: baseline; gap: 1rem; flex-wrap: wrap;
  border-bottom: 1px solid var(--line); margin-bottom: 1rem; }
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
.superseded { color: var(--muted); }
.unchanged { font-weight: normal; }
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

fn page(title: &str, repo: &str, refresh: bool, body: &str) -> String {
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
<h1><a href="/">lstr</a></h1>
<span class="muted">CI for <a href="https://github.com/{repo}">{repo}</a></span>
</header>
<main>
{body}
</main>
</body>
</html>
"#,
        title = escape(title),
        repo = escape(repo),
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
    format!(
        r#"<a href="https://github.com/{}/commit/{}"><code>{}</code></a>"#,
        escape(repo),
        escape(sha),
        escape(short(sha))
    )
}

fn source(repo: &str, job: &Job) -> String {
    match job.pr {
        Some(pr) => format!(r#"<a href="https://github.com/{}/pull/{pr}">PR #{pr}</a>"#, escape(repo)),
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
        (count(TargetState::Building) + count(TargetState::Pending), "to do"),
        (count(TargetState::Unchanged), "unchanged"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, label)| format!("{n} {label}"))
    .collect::<Vec<_>>()
    .join(" · ")
}

pub fn index(repo: &str, jobs: &[Job]) -> String {
    let mut body = String::from("<h2>Jobs</h2>\n");
    if jobs.is_empty() {
        body.push_str(r#"<p class="muted">No jobs yet. They appear here when GitHub sends a webhook.</p>"#);
        return page("lstr", repo, false, &body);
    }

    body.push_str(
        "<div class=\"table-wrap\"><table>\n<thead><tr><th>Job</th><th>State</th><th>Source</th>\
         <th>Commit</th><th>Targets</th><th>Started</th><th>Took</th></tr></thead>\n<tbody>\n",
    );
    for job in jobs {
        let _ = writeln!(
            body,
            r#"<tr><td><a href="/jobs/{id}">#{id}</a></td><td>{state}</td><td>{source}</td><td>{commit}</td><td>{summary}</td><td>{created}</td><td>{took}</td></tr>"#,
            id = job.id,
            state = badge(state_label(job.state)),
            source = source(repo, job),
            commit = commit_link(repo, &job.head),
            summary = escape(&summary(job)),
            created = datetime(job.started.unwrap_or(job.created)),
            took = escape(&job_duration(job)),
        );
    }
    body.push_str("</tbody>\n</table></div>\n");

    let active = jobs.iter().any(|j| j.state.is_active());
    page("lstr", repo, active, &body)
}

pub fn job(repo: &str, job: &Job) -> String {
    let mut body = String::new();
    let _ = write!(
        body,
        r#"<h2>Job #{id} {state}</h2>
<dl>
<dt>Source</dt><dd>{source}</dd>
<dt>Base</dt><dd>{base}</dd>
<dt>Head</dt><dd>{head}</dd>
<dt>Queued</dt><dd>{created}</dd>
"#,
        id = job.id,
        state = badge(state_label(job.state)),
        source = source(repo, job),
        base = commit_link(repo, &job.base),
        head = commit_link(repo, &job.head),
        created = datetime(job.created),
    );
    if let Some(started) = job.started {
        let _ = writeln!(body, "<dt>Started</dt><dd>{}</dd>", datetime(started));
    }
    if let Some(retry) = job.retried_as {
        let _ = writeln!(body, r#"<dt>Retried as</dt><dd><a href="/jobs/{retry}">#{retry}</a></dd>"#);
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

    page(&format!("Job #{} · lstr", job.id), repo, job.state.is_active(), &body)
}

pub fn not_found(repo: &str) -> String {
    page(
        "Not found · lstr",
        repo,
        false,
        r#"<h2>Not found</h2><p><a href="/">Back to the jobs</a></p>"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::queue::TargetStatus;

    #[test]
    fn escapes() {
        assert_eq!(escape(r#"<a href="x">'&'</a>"#), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;");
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
        let html = super::job("airone01/flake", &job);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("&lt;script&gt;") && !html.contains("<script>"));
        assert!(html.contains(r#"href="https://github.com/airone01/flake/pull/7""#));
        assert!(html.contains(r#"href="/jobs/42/packages_x86_64-linux_lstr.log""#));
        assert!(html.contains("<dd>1m 0s</dd>"));
        assert!(html.contains(r#"<a href="/jobs/43">#43</a>"#));
        // finished jobs don't auto-refresh
        assert!(!html.contains("http-equiv"));
    }
}
