//! Evaluates the derivation of every target at a ref in one `nix eval`,
//! so a job evaluates each ref once instead of once per target.

use std::{collections::BTreeMap, path::Path, process::Command};

use anyhow::{Context as _, Result, bail};
use git2::Oid;
use log::{error, trace};
use serde_json::Value;

use crate::{deriv_type::DerivType, git::checkout, targets::Target};

/// `drvPath`s are wrapped in `tryEval`, so one broken target doesn't hide
/// the others. Uncatchable errors (e.g. missing attributes) still fail
/// the whole evaluation. `FLAKE` is replaced by a locked flake reference.
const EXPR: &str = r#"
let
  flake = builtins.getFlake FLAKE;
  outputs = flake.outputs;
  drv = x: let r = builtins.tryEval x.drvPath; in if r.success then r.value else null;
in {
  packages = builtins.mapAttrs (_: builtins.mapAttrs (_: drv)) (outputs.packages or {});
  checks = builtins.mapAttrs (_: builtins.mapAttrs (_: drv)) (outputs.checks or {});
  nixosConfigurations = builtins.mapAttrs (_: cfg: {
    system = cfg.pkgs.stdenv.hostPlatform.system;
    drv = drv cfg.config.system.build.toplevel;
  }) (outputs.nixosConfigurations or {});
}
"#;

/// Each target with its `.drv` path, `None` if it failed to evaluate.
pub type Drvs = BTreeMap<String, (Target, Option<String>)>;

fn parse(json: &str) -> Result<Drvs> {
    let v: Value = serde_json::from_str(json)?;
    let mut out = Drvs::new();
    let mut add = |target: Target, drv: &Value| {
        out.insert(target.id(), (target, drv.as_str().map(String::from)));
    };

    for (name, cfg) in v["nixosConfigurations"].as_object().into_iter().flatten() {
        add(
            Target {
                target_type: DerivType::NixosConfiguration,
                name: name.clone(),
                system: cfg["system"].as_str().map(String::from),
            },
            &cfg["drv"],
        );
    }
    for target_type in [DerivType::Package, DerivType::Check] {
        for (system, drvs) in v[target_type.as_str()].as_object().into_iter().flatten() {
            for (name, drv) in drvs.as_object().into_iter().flatten() {
                add(
                    Target {
                        target_type: target_type.clone(),
                        name: name.clone(),
                        system: Some(system.clone()),
                    },
                    drv,
                );
            }
        }
    }
    Ok(out)
}

/// A Nix string literal.
fn nix_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' | '$' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Checks out `oid` from `repo_dir` and evaluates all targets there.
///
/// The evaluation is pure: pinned to the commit, it can't read files
/// outside the flake's sources, like LSTR's secrets, nor the environment.
pub fn eval_drvs(repo_dir: &Path, r#ref: &str, oid: Oid) -> Result<Drvs> {
    let (tmp_path, tmpdir) = checkout(repo_dir, oid)?;
    trace!("Evaluating all targets at '{ref}'");

    let flake = format!("git+file://{}?rev={oid}", tmp_path.display());
    let expr = EXPR.replace("FLAKE", &nix_string(&flake));
    let out = Command::new("nix")
        .current_dir(&tmp_path)
        .args(["eval", "--pure-eval", "--json", "--expr", &expr])
        .output()
        .context("Failed to run `nix eval`")?;
    tmpdir
        .close()
        .unwrap_or_else(|err| error!("Failed to close temp dir: {err}"));

    if !out.status.success() {
        bail!(
            "Evaluation of targets at '{ref}' failed ({}):\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim_end()
        );
    }
    parse(&String::from_utf8(out.stdout)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nix_strings() {
        assert_eq!(nix_string(r#"a"b\c${d}"#), r#""a\"b\\c\${d}""#);
    }

    #[test]
    fn parses_targets() {
        let drvs = parse(
            r#"{
              "nixosConfigurations": {"hercules": {"system": "aarch64-linux", "drv": "/nix/store/h.drv"}},
              "packages": {
                "x86_64-linux": {"lstr": "/nix/store/l.drv", "broken": null},
                "aarch64-linux": {"lstr": "/nix/store/la.drv"}
              },
              "checks": {"x86_64-linux": {"e2e": "/nix/store/e.drv"}}
            }"#,
        )
        .unwrap();

        let (t, drv) = &drvs["nixosConfigurations/hercules"];
        assert_eq!(t.system.as_deref(), Some("aarch64-linux"));
        assert_eq!(drv.as_deref(), Some("/nix/store/h.drv"));
        assert_eq!(
            drvs["packages/x86_64-linux/lstr"].1.as_deref(),
            Some("/nix/store/l.drv")
        );
        assert_eq!(
            drvs["packages/aarch64-linux/lstr"].1.as_deref(),
            Some("/nix/store/la.drv")
        );
        assert_eq!(drvs["packages/x86_64-linux/broken"].1, None);
        let (t, drv) = &drvs["checks/x86_64-linux/e2e"];
        assert_eq!(t.target_type, DerivType::Check);
        assert_eq!(drv.as_deref(), Some("/nix/store/e.drv"));
    }
}
