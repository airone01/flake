use std::{path::PathBuf, process::Command, thread};

use anyhow::{Context as _, Result, anyhow, bail};
use log::{error, info, trace, warn};
use serde_json::{Value, json};

use crate::{
    deriv_type::DerivType,
    diff::{log_diff, pretty_json},
    git::checkout,
};

fn gen_eval_targets(path: PathBuf) -> Command {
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

  nixosConfigurations = builtins.attrNames (outputs.nixosConfigurations or {});
in {
  inherit packages nixosConfigurations;
}
",
        );
    cmd
}

fn eval_available_targets(
    repo_dir: PathBuf,
    r#ref: String,
    destroy_after_use: bool,
) -> Result<String> {
    let (tmp_path, tmpdir) = checkout(repo_dir, r#ref.clone())?;

    let out = gen_eval_targets(tmp_path)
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

/// One GitHub Actions matrix entry: `{type, target, system?, os}`.
pub fn ci_item(target_type: &DerivType, target: &str, system: Option<&str>) -> Value {
    let mut item = json!({
        "type": target_type.as_str(),
        "target": target,
        "os": "ubuntu-latest",
    });
    if let (DerivType::Package, Some(system)) = (target_type, system) {
        item["system"] = json!(system);
    }
    item
}

/// GitHub Actions matrix: `{"include": [ci_item, ...]}`.
fn ci_matrix(targets_json: &str) -> Result<String> {
    let targets: Value = serde_json::from_str(targets_json)?;
    let mut include = Vec::new();

    for target in targets["nixosConfigurations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        include.push(ci_item(&DerivType::NixosConfiguration, target, None));
    }

    for (system, names) in targets["packages"].as_object().into_iter().flatten() {
        for target in names
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            include.push(ci_item(&DerivType::Package, target, Some(system)));
        }
    }

    Ok(json!({ "include": include }).to_string())
}

pub fn diff_available_targets(
    repo_dir: PathBuf,
    base_ref: String,
    head_ref: String,
    destroy_after_use: bool,
    ci: bool,
) -> Result<()> {
    let rd = repo_dir.clone();
    let dau = destroy_after_use.clone();
    let br = base_ref.clone();
    let hr = head_ref.clone();

    let handle_base = thread::spawn(move || eval_available_targets(rd, br, dau));
    let handle_head =
        thread::spawn(move || eval_available_targets(repo_dir, hr, destroy_after_use));

    let base_json = handle_base
        .join()
        .map_err(|_| anyhow!("Base evaluation thread panicked"))?
        .context("Failed to list targets on base ref")?;
    let head_json = handle_head
        .join()
        .map_err(|_| anyhow!("Head evaluation thread panicked"))?
        .context("Failed to list targets on head ref")?;

    if ci {
        println!("{}", ci_matrix(&head_json)?);
    } else {
        print!("{head_json}");
    }

    if head_json == base_json {
        info!("There are no diffs");
    } else {
        let base_pretty = pretty_json(base_json)?;
        let head_pretty = pretty_json(head_json)?;

        log_diff(&base_ref, &head_ref, base_pretty, head_pretty);
    }

    Ok(())
}
