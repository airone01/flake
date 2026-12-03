use std::{path::Path, process::Command, thread};

use anyhow::{Context as _, Result, anyhow, bail};
use git2::Oid;
use log::{error, info, trace, warn};
use serde_json::{Value, json};

use crate::{
    deriv_type::DerivType,
    diff::{log_diff, pretty_json},
    git::{checkout, resolve},
};

fn gen_eval_targets(path: &Path) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("eval")
        .arg("--impure")
        .arg("--json")
        .arg("--expr")
        .arg(
            "
let
  flake = builtins.getFlake (toString ./.);
  outputs = flake.outputs;

  packages = builtins.mapAttrs (
    system: sysPkgs:
    builtins.attrNames sysPkgs
  ) (outputs.packages or {});

  nixosConfigurations = builtins.mapAttrs (
    _: cfg:
    cfg.pkgs.stdenv.hostPlatform.system
  ) (outputs.nixosConfigurations or {});
in {
  inherit packages nixosConfigurations;
}
",
        );
    cmd
}

fn eval_available_targets(
    repo_dir: &Path,
    r#ref: &str,
    oid: Oid,
    destroy_after_use: bool,
) -> Result<String> {
    let (tmp_path, tmpdir) = checkout(repo_dir, oid)?;

    let out = gen_eval_targets(&tmp_path)
        .output()
        .context("Failed to run `nix eval`")?;
    if !out.status.success() {
        bail!(
            "Evaluation of available targets at '{}' failed ({}):\n{}",
            r#ref,
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    if destroy_after_use {
        trace!("Destroying '{}' after use", tmpdir.path().to_str().unwrap());
        tmpdir
            .close()
            .unwrap_or_else(|error| error!("Failed to close temp dir {}", error));
    } else {
        warn!("Temp dir '{}' left behind", tmpdir.path().to_str().unwrap())
    }

    Ok(String::from_utf8(out.stdout.clone())?)
}

fn runner_for(system: Option<&str>) -> &'static str {
    match system {
        Some("aarch64-linux") => "ubuntu-24.04-arm",
        _ => "ubuntu-latest",
    }
}

/// A buildable flake output, as listed on a ref.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub target_type: DerivType,
    pub name: String,
    pub system: Option<String>,
}

impl Target {
    /// Stable identifier, used for status contexts and log file names.
    pub fn id(&self) -> String {
        format!("{}/{}", self.target_type.as_str(), self.name)
    }
}

/// Parses the output of `gen_eval_targets`.
fn parse_targets(targets_json: &str) -> Result<Vec<Target>> {
    let targets: Value = serde_json::from_str(targets_json)?;
    let mut out = Vec::new();

    for (name, system) in targets["nixosConfigurations"]
        .as_object()
        .into_iter()
        .flatten()
    {
        out.push(Target {
            target_type: DerivType::NixosConfiguration,
            name: name.clone(),
            system: system.as_str().map(String::from),
        });
    }

    for (system, names) in targets["packages"].as_object().into_iter().flatten() {
        for name in names
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            out.push(Target {
                target_type: DerivType::Package,
                name: name.to_string(),
                system: Some(system.clone()),
            });
        }
    }

    Ok(out)
}

/// One GitHub Actions matrix entry: `{type, target, system?, os}`.
pub fn ci_item(target_type: &DerivType, target: &str, system: Option<&str>) -> Value {
    let mut item = json!({
        "type": target_type.as_str(),
        "target": target,
        "os": runner_for(system),
    });
    if let Some(system) = system {
        item["system"] = json!(system);
    }
    item
}

/// GitHub Actions matrix: `{"include": [ci_item, ...]}`.
fn ci_matrix(targets_json: &str) -> Result<String> {
    let include: Vec<Value> = parse_targets(targets_json)?
        .iter()
        .map(|t| ci_item(&t.target_type, &t.name, t.system.as_deref()))
        .collect();
    Ok(json!({ "include": include }).to_string())
}

/// Evaluates the available targets on both refs in parallel.
/// Returns the raw JSON of (base, head).
fn eval_both(
    repo_dir: &Path,
    base_ref: &str,
    head_ref: &str,
    destroy_after_use: bool,
) -> Result<(String, String)> {
    let base_oid = resolve(repo_dir, base_ref)?;
    let head_oid = resolve(repo_dir, head_ref)?;

    let eval =
        |r#ref: &str, oid: Oid| eval_available_targets(repo_dir, r#ref, oid, destroy_after_use);

    let (base_json, head_json) = thread::scope(|s| {
        let base = s.spawn(|| eval(base_ref, base_oid));
        let head = s.spawn(|| eval(head_ref, head_oid));
        (base.join(), head.join())
    });

    let base_json = base_json
        .map_err(|_| anyhow!("Base evaluation thread panicked"))?
        .context("Failed to list targets on base ref")?;
    let head_json = head_json
        .map_err(|_| anyhow!("Head evaluation thread panicked"))?
        .context("Failed to list targets on head ref")?;
    Ok((base_json, head_json))
}

/// Lists the targets available on `head_ref`. Only head matters for what
/// to build, so base isn't evaluated.
pub fn list_targets(repo_dir: &Path, head_ref: &str, destroy_after_use: bool) -> Result<Vec<Target>> {
    let head_oid = resolve(repo_dir, head_ref)?;
    let json = eval_available_targets(repo_dir, head_ref, head_oid, destroy_after_use)
        .context("Failed to list targets on head ref")?;
    parse_targets(&json)
}

pub fn diff_available_targets(
    repo_dir: &Path,
    base_ref: &str,
    head_ref: &str,
    destroy_after_use: bool,
    ci: bool,
) -> Result<()> {
    let (base_json, head_json) = eval_both(repo_dir, base_ref, head_ref, destroy_after_use)?;

    if ci {
        println!("{}", ci_matrix(&head_json)?);
    } else {
        print!("{head_json}");
    }

    if head_json == base_json {
        info!("There are no diffs");
    } else {
        let base_pretty = pretty_json(&base_json)?;
        let head_pretty = pretty_json(&head_json)?;

        log_diff(&base_ref, &head_ref, base_pretty, head_pretty);
    }

    Ok(())
}
