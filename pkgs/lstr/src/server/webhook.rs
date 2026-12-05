use anyhow::{Context as _, Result, bail};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;

/// What a webhook asks lstr to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub pr: Option<u64>,
    pub base: String,
    pub head: String,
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

/// Turns a webhook into a job request. `Ok(None)` means "valid, but nothing
/// to do" (ping, other branches, closed PRs, forks...).
pub fn parse(event: &str, body: &[u8], repo: &str, branch: &str) -> Result<Option<Request>> {
    let payload: Value = serde_json::from_slice(body).context("Invalid JSON payload")?;

    if str_at(&payload, "/repository/full_name")? != repo {
        bail!("Webhook is for another repository");
    }

    match event {
        "ping" => Ok(None),
        "push" => {
            let deleted = payload["deleted"].as_bool().unwrap_or(false);
            if deleted || str_at(&payload, "/ref")? != format!("refs/heads/{branch}") {
                return Ok(None);
            }
            Ok(Some(Request {
                pr: None,
                base: str_at(&payload, "/before")?.to_string(),
                head: str_at(&payload, "/after")?.to_string(),
            }))
        }
        "pull_request" => {
            let action = str_at(&payload, "/action")?;
            if !matches!(action, "opened" | "synchronize" | "reopened") {
                return Ok(None);
            }
            // Evaluating a flake runs its code: never do it for forks
            let head_repo = payload
                .pointer("/pull_request/head/repo/full_name")
                .and_then(Value::as_str);
            if head_repo != Some(repo) {
                log::warn!(
                    "Ignoring PR from '{}'",
                    head_repo.unwrap_or("<deleted fork>")
                );
                return Ok(None);
            }
            Ok(Some(Request {
                pr: payload
                    .pointer("/pull_request/number")
                    .and_then(Value::as_u64),
                base: str_at(&payload, "/pull_request/base/sha")?.to_string(),
                head: str_at(&payload, "/pull_request/head/sha")?.to_string(),
            }))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "airone01/flake";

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

    fn pr(action: &str, head_repo: &str) -> Vec<u8> {
        serde_json::json!({
            "action": action,
            "repository": {"full_name": REPO},
            "pull_request": {
                "number": 7,
                "base": {"sha": "aaa"},
                "head": {"sha": "bbb", "repo": {"full_name": head_repo}},
            },
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn pull_request() {
        assert_eq!(
            parse("pull_request", &pr("synchronize", REPO), REPO, "main").unwrap(),
            Some(Request {
                pr: Some(7),
                base: "aaa".into(),
                head: "bbb".into()
            })
        );
        assert_eq!(
            parse("pull_request", &pr("closed", REPO), REPO, "main").unwrap(),
            None
        );
        assert_eq!(
            parse("pull_request", &pr("opened", "evil/flake"), REPO, "main").unwrap(),
            None
        );
    }

    #[test]
    fn push() {
        let body = |r: &str| {
            serde_json::json!({
                "ref": r, "before": "aaa", "after": "bbb",
                "repository": {"full_name": REPO},
            })
            .to_string()
            .into_bytes()
        };
        assert_eq!(
            parse("push", &body("refs/heads/main"), REPO, "main").unwrap(),
            Some(Request {
                pr: None,
                base: "aaa".into(),
                head: "bbb".into()
            })
        );
        assert_eq!(
            parse("push", &body("refs/heads/dev"), REPO, "main").unwrap(),
            None
        );
    }

    #[test]
    fn other_repo() {
        assert!(parse("pull_request", &pr("opened", REPO), "someone/else", "main").is_err());
    }
}
