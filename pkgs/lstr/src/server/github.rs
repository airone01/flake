use std::time::Duration;

use log::{info, warn};
use serde_json::json;

#[derive(Debug, Clone, Copy)]
pub enum State {
    Pending,
    Success,
    Failure,
    Error,
}

impl State {
    fn as_str(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Success => "success",
            State::Failure => "failure",
            State::Error => "error",
        }
    }
}

/// Posts commit statuses. Without a token, statuses are only logged.
pub struct GitHub {
    repo: String,
    token: Option<String>,
    agent: ureq::Agent,
}

impl GitHub {
    pub fn new(repo: String, token: Option<String>) -> Self {
        // A slow GitHub must not hold up builds, or startup
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        Self { repo, token, agent }
    }

    /// Failures are logged, never fatal: a missing status shouldn't kill a build.
    pub fn status(
        &self,
        sha: &str,
        context: &str,
        state: State,
        description: &str,
        url: Option<&str>,
    ) {
        // GitHub rejects descriptions over 140 characters
        let description: String = description.chars().take(140).collect();
        let Some(token) = &self.token else {
            info!(
                "[dry-run] {sha:.8} {context}: {} ({description})",
                state.as_str()
            );
            return;
        };

        let mut body = json!({
            "state": state.as_str(),
            "context": context,
            "description": description,
        });
        if let Some(url) = url {
            body["target_url"] = json!(url);
        }

        let res = self
            .agent
            .post(format!(
                "https://api.github.com/repos/{}/statuses/{sha}",
                self.repo
            ))
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "lstr")
            .send_json(&body);
        if let Err(err) = res {
            warn!("Failed to post status '{context}' on {sha:.8}: {err}");
        }
    }
}
