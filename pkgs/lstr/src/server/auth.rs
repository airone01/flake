//! GitHub OAuth login.
//!
//! Flow: `/auth/github` stores a random `state` in a short-lived cookie and
//! redirects to GitHub; GitHub redirects back to `/auth/github/callback`
//! with a code and the same state; the code is exchanged for a token, used
//! once to read the profile, then dropped. LSTR keeps no GitHub token.

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;

use super::{
    db::{GitHubProfile, User},
    github::Urls,
};

pub struct OAuth {
    pub client_id: String,
    client_secret: String,
    /// `<public url>/auth/github/callback`, must match the OAuth app
    pub redirect_uri: String,
    urls: Urls,
    agent: ureq::Agent,
}

/// Who is looking at a page.
#[derive(Debug, Clone, Default)]
pub struct Viewer {
    pub user: Option<User>,
    /// For forms that change something, e.g. logging out
    pub csrf: Option<String>,
    /// False when no OAuth app is configured
    pub login_enabled: bool,
    /// Approves repositories
    pub admin: bool,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

impl OAuth {
    pub fn new(client_id: String, client_secret: String, public_url: &str, urls: Urls) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        Self {
            client_id,
            client_secret,
            redirect_uri: format!("{}/auth/github/callback", public_url.trim_end_matches('/')),
            urls,
            agent,
        }
    }

    /// Where to send the browser. No scope: only the public profile is read.
    pub fn authorize_url(&self, state: &str) -> String {
        format!(
            "{}/login/oauth/authorize?client_id={}&redirect_uri={}&state={}&allow_signup=true",
            self.urls.web,
            encode(&self.client_id),
            encode(&self.redirect_uri),
            encode(state)
        )
    }

    /// Trades the callback's code for the user's profile. Blocking.
    pub fn profile(&self, code: &str) -> Result<GitHubProfile> {
        let token: TokenResponse = self
            .agent
            .post(format!("{}/login/oauth/access_token", self.urls.web))
            .header("Accept", "application/json")
            .header("User-Agent", "LSTR")
            .send_form([
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("code", code),
                ("redirect_uri", self.redirect_uri.as_str()),
            ])
            .context("Failed to reach GitHub")?
            .body_mut()
            .read_json()
            .context("Unexpected answer from GitHub")?;
        let Some(access_token) = token.access_token else {
            bail!(
                "GitHub refused the login: {}",
                token
                    .error_description
                    .or(token.error)
                    .unwrap_or_else(|| "no reason given".into())
            );
        };

        self.agent
            .get(format!("{}/user", self.urls.api))
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "LSTR")
            .call()
            .context("Failed to read the GitHub profile")?
            .body_mut()
            .read_json()
            .context("Unexpected GitHub profile")
    }
}

/// Percent-encodes a query parameter value.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Compares secrets without leaking where they differ through timing.
pub fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// Only local paths are allowed as a post-login destination, so the login
/// can't be used to send people to another site.
pub fn safe_next(next: Option<&str>) -> &str {
    match next {
        Some(n) if n.starts_with('/') && !n.starts_with("//") && !n.contains('\\') => n,
        _ => "/",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_is_encoded() {
        let o = OAuth::new(
            "id".into(),
            "secret".into(),
            "https://lstr.air1.one/",
            Urls::default(),
        );
        assert!(
            o.authorize_url("s")
                .starts_with("https://github.com/login/oauth/authorize?")
        );
        assert_eq!(o.redirect_uri, "https://lstr.air1.one/auth/github/callback");
        let url = o.authorize_url("a b&c");
        assert!(
            url.contains("redirect_uri=https%3A%2F%2Flstr.air1.one%2Fauth%2Fgithub%2Fcallback")
        );
        assert!(url.contains("state=a%20b%26c"));
        assert!(!url.contains("secret"));
    }

    #[test]
    fn secrets_and_redirects() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "abcd"));

        assert_eq!(safe_next(Some("/jobs/1")), "/jobs/1");
        assert_eq!(safe_next(Some("//evil.example")), "/");
        assert_eq!(safe_next(Some("https://evil.example")), "/");
        assert_eq!(safe_next(Some("/\\evil.example")), "/");
        assert_eq!(safe_next(None), "/");
    }
}
