use anyhow::{Context as _, Result};
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;

use super::{db::RepoInfo, github::Installation};

/// What a webhook asks LSTR to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// GitHub's repository id
    pub repo_id: i64,
    /// `owner/name`
    pub repo: String,
    pub pr: Option<u64>,
    pub base: String,
    pub head: String,
}

/// What a webhook means for LSTR.
#[derive(Debug)]
pub enum Event {
    /// Valid, but nothing to do (ping, closed PRs, forks...)
    Ignored,
    /// The app was installed on these repositories, by `sender`
    Added {
        installation: Installation,
        repos: Vec<RepoInfo>,
        sender: Sender,
    },
    /// The app was removed from these repositories
    Removed { repos: Vec<i64> },
    /// The app was uninstalled or suspended
    Uninstalled { installation: i64 },
    /// Something to build, if the repository is enabled
    Build {
        repo: RepoInfo,
        /// The branch being built: the pushed branch, or a PR's head branch.
        /// Always a branch of `repo` itself, never a fork's (forks are
        /// `Ignored` below), so it is safe to match skip patterns against.
        branch: String,
        /// The repository's default branch, for pushes only; `None` for PRs.
        push: Option<String>,
        request: Request,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sender {
    pub id: i64,
    pub login: String,
}

/// Checks GitHub's `X-Hub-Signature-256: sha256=<hex>` against the body,
/// in constant time.
pub fn verify(secret: &[u8], body: &[u8], signature: Option<&str>) -> bool {
    let Some(hex_sig) = signature.and_then(|s| s.strip_prefix("sha256=")) else {
        return false;
    };
    let Ok(sig) = hex::decode(hex_sig) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&sig).is_ok()
}

fn str_at<'a>(v: &'a Value, ptr: &str) -> Result<&'a str> {
    v.pointer(ptr)
        .and_then(Value::as_str)
        .with_context(|| format!("Missing '{ptr}' in payload"))
}

fn field<T: serde::de::DeserializeOwned>(v: &Value, ptr: &str) -> Result<T> {
    let v = v
        .pointer(ptr)
        .with_context(|| format!("Missing '{ptr}' in payload"))?;
    serde_json::from_value(v.clone()).with_context(|| format!("Invalid '{ptr}' in payload"))
}

/// Reads a webhook sent to the GitHub App.
pub fn parse(event: &str, body: &[u8]) -> Result<Event> {
    let payload: Value = serde_json::from_slice(body).context("Invalid JSON payload")?;
    let action = payload["action"].as_str().unwrap_or_default();

    match (event, action) {
        ("installation", "created") => Ok(Event::Added {
            installation: field(&payload, "/installation")?,
            repos: field::<Option<_>>(&payload, "/repositories")?.unwrap_or_default(),
            sender: field(&payload, "/sender")?,
        }),
        ("installation", "deleted" | "suspend") => Ok(Event::Uninstalled {
            installation: field(&payload, "/installation/id")?,
        }),
        ("installation_repositories", "added") => Ok(Event::Added {
            installation: field(&payload, "/installation")?,
            repos: field(&payload, "/repositories_added")?,
            sender: field(&payload, "/sender")?,
        }),
        ("installation_repositories", "removed") => {
            let repos: Vec<RepoInfo> = field(&payload, "/repositories_removed")?;
            Ok(Event::Removed {
                repos: repos.iter().map(|r| r.id).collect(),
            })
        }
        ("push", _) => {
            let deleted = payload["deleted"].as_bool().unwrap_or(false);
            let Some(branch) = str_at(&payload, "/ref")?.strip_prefix("refs/heads/") else {
                return Ok(Event::Ignored);
            };
            if deleted {
                return Ok(Event::Ignored);
            }
            let repo: RepoInfo = field(&payload, "/repository")?;
            Ok(Event::Build {
                branch: branch.to_string(),
                push: Some(str_at(&payload, "/repository/default_branch")?.to_string()),
                request: Request {
                    repo_id: repo.id,
                    repo: repo.full_name.clone(),
                    pr: None,
                    base: str_at(&payload, "/before")?.to_string(),
                    head: str_at(&payload, "/after")?.to_string(),
                },
                repo,
            })
        }
        ("pull_request", "opened" | "synchronize" | "reopened") => {
            let repo: RepoInfo = field(&payload, "/repository")?;
            // Evaluating a flake runs its code: never do it for forks
            let head_repo = payload
                .pointer("/pull_request/head/repo/id")
                .and_then(Value::as_i64);
            if head_repo != Some(repo.id) {
                log::warn!(
                    "Ignoring a PR to {} from '{}'",
                    repo.full_name,
                    payload
                        .pointer("/pull_request/head/repo/full_name")
                        .and_then(Value::as_str)
                        .unwrap_or("<deleted fork>")
                );
                return Ok(Event::Ignored);
            }
            Ok(Event::Build {
                branch: str_at(&payload, "/pull_request/head/ref")?.to_string(),
                push: None,
                request: Request {
                    repo_id: repo.id,
                    repo: repo.full_name.clone(),
                    pr: payload
                        .pointer("/pull_request/number")
                        .and_then(Value::as_u64),
                    base: str_at(&payload, "/pull_request/base/sha")?.to_string(),
                    head: str_at(&payload, "/pull_request/head/sha")?.to_string(),
                },
                repo,
            })
        }
        _ => Ok(Event::Ignored),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &[u8], body: &[u8]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).unwrap();
        mac.update(body);
        format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn signature() {
        let body = br#"{"zen":"hi"}"#;
        let sig = sign(b"secret", body);
        assert!(verify(b"secret", body, Some(&sig)));
        assert!(!verify(b"other", body, Some(&sig)));
        assert!(!verify(b"secret", b"tampered", Some(&sig)));
        assert!(!verify(b"secret", body, None));
        assert!(!verify(b"secret", body, Some("sha1=abcd")));
    }

    #[test]
    fn known_signature() {
        // printf 'hello' | openssl dgst -sha256 -hmac key
        let sig = "sha256=9307b3b915efb5171ff14d8cb55fbcc798c6c0ef1456d66ded1a6aa723a58b7b";
        assert!(verify(b"key", b"hello", Some(sig)));
    }

    fn repo() -> serde_json::Value {
        serde_json::json!({"id": 1, "full_name": "me/flake", "private": false, "default_branch": "main"})
    }

    fn pr(action: &str, head_repo: i64) -> Vec<u8> {
        serde_json::json!({
            "action": action,
            "repository": repo(),
            "pull_request": {
                "number": 7,
                "base": {"sha": "aaa"},
                "head": {"sha": "bbb", "ref": "feature", "repo": {"id": head_repo, "full_name": "x/flake"}},
            },
        })
        .to_string()
        .into_bytes()
    }

    fn request(pr: Option<u64>) -> Request {
        Request {
            repo_id: 1,
            repo: "me/flake".into(),
            pr,
            base: "aaa".into(),
            head: "bbb".into(),
        }
    }

    #[test]
    fn pull_request() {
        let Event::Build {
            branch,
            push,
            request: r,
            ..
        } = parse("pull_request", &pr("synchronize", 1)).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (branch.as_str(), push, r),
            ("feature", None, request(Some(7)))
        );
        assert!(matches!(
            parse("pull_request", &pr("closed", 1)).unwrap(),
            Event::Ignored
        ));
        assert!(matches!(
            parse("pull_request", &pr("opened", 666)).unwrap(),
            Event::Ignored
        ));
    }

    #[test]
    fn push() {
        let body = |r: &str, deleted: bool| {
            serde_json::json!({
                "ref": r, "before": "aaa", "after": "bbb", "deleted": deleted,
                "repository": repo(),
            })
            .to_string()
            .into_bytes()
        };
        let Event::Build {
            branch,
            push,
            request: r,
            repo,
        } = parse("push", &body("refs/heads/dev", false)).unwrap()
        else {
            panic!()
        };
        assert_eq!((branch.as_str(), push), ("dev", Some("main".into())));
        assert_eq!((r, repo.id), (request(None), 1));
        assert!(matches!(
            parse("push", &body("refs/tags/v1", false)).unwrap(),
            Event::Ignored
        ));
        assert!(matches!(
            parse("push", &body("refs/heads/dev", true)).unwrap(),
            Event::Ignored
        ));
    }

    #[test]
    fn installations() {
        let sender = serde_json::json!({"id": 5, "login": "me"});
        let inst =
            serde_json::json!({"id": 10, "account": {"id": 5, "login": "me", "type": "User"}});
        let created = serde_json::json!({
            "action": "created", "installation": inst, "sender": sender,
            "repositories": [{"id": 1, "full_name": "me/flake", "private": false}],
        });
        let Event::Added {
            installation,
            repos,
            sender: s,
        } = parse("installation", created.to_string().as_bytes()).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (installation.id, repos.len(), s.login.as_str()),
            (10, 1, "me")
        );

        let removed = serde_json::json!({
            "action": "removed", "installation": inst, "sender": sender,
            "repositories_added": [], "repositories_removed": [{"id": 1, "full_name": "me/flake"}],
        });
        let Event::Removed { repos } =
            parse("installation_repositories", removed.to_string().as_bytes()).unwrap()
        else {
            panic!()
        };
        assert_eq!(repos, vec![1]);

        let deleted =
            serde_json::json!({"action": "deleted", "installation": inst, "sender": sender});
        assert!(matches!(
            parse("installation", deleted.to_string().as_bytes()).unwrap(),
            Event::Uninstalled { installation: 10 }
        ));
        assert!(matches!(parse("ping", b"{}").unwrap(), Event::Ignored));
        assert!(parse("push", b"{").is_err());
    }
}
