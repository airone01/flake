//! Talking to GitHub as the LSTR GitHub App: commit statuses on the
//! repositories it's installed on, and listing those installations.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use anyhow::{Context as _, Result};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use log::{info, warn};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{db::RepoInfo, queue::now};

/// Where GitHub is. Tests point these at a fake.
#[derive(Debug, Clone)]
pub struct Urls {
    /// e.g. `https://github.com`: OAuth, app pages, clones
    pub web: String,
    /// e.g. `https://api.github.com`
    pub api: String,
}

impl Default for Urls {
    fn default() -> Self {
        Self {
            web: "https://github.com".into(),
            api: "https://api.github.com".into(),
        }
    }
}

impl Urls {
    pub fn new(web: &str, api: &str) -> Self {
        Self {
            web: web.trim_end_matches('/').into(),
            api: api.trim_end_matches('/').into(),
        }
    }

    pub fn clone_url(&self, full_name: &str) -> String {
        format!("{}/{full_name}.git", self.web)
    }
}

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

/// The GitHub App's identity.
pub struct App {
    pub id: u64,
    /// For `https://github.com/apps/<slug>`
    pub slug: String,
    key: EncodingKey,
}

impl App {
    pub fn new(id: u64, slug: String, pem: &[u8]) -> Result<Self> {
        let key = EncodingKey::from_rsa_pem(pem).context("Invalid GitHub App private key")?;
        Ok(Self { id, slug, key })
    }
}

#[derive(Serialize)]
struct Claims {
    iat: u64,
    exp: u64,
    iss: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Account {
    pub id: i64,
    pub login: String,
    #[serde(rename = "type", default)]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Installation {
    pub id: i64,
    pub account: Account,
}

#[derive(Deserialize)]
struct InstallationRepos {
    repositories: Vec<RepoInfo>,
}

#[derive(Deserialize)]
struct InstallationToken {
    token: String,
}

/// Installation tokens last an hour; they're renewed a bit before.
const TOKEN_TTL: u64 = 50 * 60;
const PAGE: usize = 100;

/// Without an app, statuses are only logged.
pub struct GitHub {
    app: Option<App>,
    urls: Urls,
    agent: ureq::Agent,
    /// installation id → (token, expiry)
    tokens: Mutex<HashMap<i64, (String, u64)>>,
}

impl GitHub {
    pub fn new(app: Option<App>, urls: Urls) -> Self {
        // A slow GitHub must not hold up builds, or startup
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        Self {
            app,
            urls,
            agent,
            tokens: Mutex::new(HashMap::new()),
        }
    }

    pub fn enabled(&self) -> bool {
        self.app.is_some()
    }

    /// Where people install the app on their repositories.
    pub fn install_url(&self) -> Option<String> {
        self.app
            .as_ref()
            .map(|a| format!("{}/apps/{}/installations/new", self.urls.web, a.slug))
    }

    /// Authenticates as the app itself, for the `/app` endpoints.
    fn jwt(&self, app: &App) -> Result<String> {
        let now = now();
        let claims = Claims {
            // GitHub allows 60s of clock drift
            iat: now - 60,
            exp: now + 9 * 60,
            iss: app.id.to_string(),
        };
        jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &app.key)
            .context("Failed to sign the GitHub App JWT")
    }

    fn get(&self, url: &str, auth: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.agent
            .get(url)
            .header("Authorization", format!("Bearer {auth}"))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "LSTR")
    }

    fn post(&self, url: &str, auth: &str) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
        self.agent
            .post(url)
            .header("Authorization", format!("Bearer {auth}"))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "LSTR")
    }

    /// A token acting on one installation's repositories.
    fn installation_token(&self, app: &App, installation: i64) -> Result<String> {
        let now = now();
        if let Some((token, expires)) = self.tokens.lock().unwrap().get(&installation)
            && *expires > now
        {
            return Ok(token.clone());
        }
        let token: InstallationToken = self
            .post(
                &format!(
                    "{}/app/installations/{installation}/access_tokens",
                    self.urls.api
                ),
                &self.jwt(app)?,
            )
            .send_empty()
            .with_context(|| format!("Failed to get a token for installation {installation}"))?
            .body_mut()
            .read_json()?;
        self.tokens
            .lock()
            .unwrap()
            .insert(installation, (token.token.clone(), now + TOKEN_TTL));
        Ok(token.token)
    }

    /// Every installation of the app, with its repositories.
    pub fn installations(&self) -> Result<Vec<(Installation, Vec<RepoInfo>)>> {
        let Some(app) = &self.app else {
            return Ok(Vec::new());
        };
        let jwt = self.jwt(app)?;
        let mut installations: Vec<Installation> = Vec::new();
        for page in 1.. {
            let batch: Vec<Installation> = self
                .get(
                    &format!(
                        "{}/app/installations?per_page={PAGE}&page={page}",
                        self.urls.api
                    ),
                    &jwt,
                )
                .call()
                .context("Failed to list the app's installations")?
                .body_mut()
                .read_json()?;
            let done = batch.len() < PAGE;
            installations.extend(batch);
            if done {
                break;
            }
        }

        let mut out = Vec::new();
        for inst in installations {
            let token = self.installation_token(app, inst.id)?;
            let mut repos = Vec::new();
            for page in 1.. {
                let batch: InstallationRepos = self
                    .get(
                        &format!(
                            "{}/installation/repositories?per_page={PAGE}&page={page}",
                            self.urls.api
                        ),
                        &token,
                    )
                    .call()
                    .with_context(|| {
                        format!("Failed to list the repositories of {}", inst.account.login)
                    })?
                    .body_mut()
                    .read_json()?;
                let done = batch.repositories.len() < PAGE;
                repos.extend(batch.repositories);
                if done {
                    break;
                }
            }
            out.push((inst, repos));
        }
        Ok(out)
    }

    /// Statuses for one repository.
    pub fn repo<'a>(&'a self, full_name: &'a str, installation: Option<i64>) -> Statuses<'a> {
        Statuses {
            github: self,
            repo: full_name,
            installation,
        }
    }
}

/// Posts commit statuses on one repository.
pub struct Statuses<'a> {
    github: &'a GitHub,
    repo: &'a str,
    installation: Option<i64>,
}

impl Statuses<'_> {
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
        let (Some(app), Some(installation)) = (&self.github.app, self.installation) else {
            info!(
                "[dry-run] {} {sha:.8} {context}: {} ({description})",
                self.repo,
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
            .github
            .installation_token(app, installation)
            .and_then(|token| {
                self.github
                    .post(
                        &format!(
                            "{}/repos/{}/statuses/{sha}",
                            self.github.urls.api, self.repo
                        ),
                        &token,
                    )
                    .send_json(&body)
                    .map_err(Into::into)
            });
        if let Err(err) = res {
            warn!(
                "Failed to post status '{context}' on {}@{sha:.8}: {err:#}",
                self.repo
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_without_app() {
        let gh = GitHub::new(None, Urls::default());
        assert!(!gh.enabled());
        assert_eq!(gh.install_url(), None);
        assert!(gh.installations().unwrap().is_empty());
        // Only logs
        gh.repo("o/r", Some(1))
            .status("abc", "LSTR", State::Pending, "x", None);
    }

    #[test]
    fn rejects_bad_keys() {
        assert!(App::new(1, "lstr".into(), b"not a key").is_err());
    }
}
