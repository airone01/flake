use std::fmt::Display;
use std::{path::PathBuf, process::Command, thread};

use anyhow::{Context as _, Result, anyhow, bail};
use log::{error, info, trace, warn};

use crate::deriv_type::DerivType;
use crate::diff::{log_diff, pretty_json};
use crate::git::checkout;

fn gen_eval_package(path: PathBuf, target: String, system: Option<String>) -> Command {
    let system = system.map_or_else(
        || "builtins.currentSystem".to_string(),
        |s| format!("\"{s}\""),
    );
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("eval")
        .arg("--impure")
        .arg("--expr")
        .arg(format!(
            "
let
  flake = builtins.getFlake (toString ./.);
  system_name = \"{target}\";
in
  flake.outputs.packages.${{{system}}}.${{system_name}}.drvPath
",
        ));
    cmd
}

fn gen_eval_nixos_configuration(path: PathBuf, target: String, _system: Option<String>) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("eval")
        .arg("--impure")
        .arg("--expr")
        .arg(format!(
            "
let
  flake = builtins.getFlake (toString ./.);
  system_name = \"{target}\";
in
  flake.outputs.nixosConfigurations.${{system_name}}.config.system.build.toplevel.drvPath
",
        ));
    cmd
}

fn eval_one_target(
    target: String,
    target_type: DerivType,
    system: Option<String>,
    repo_dir: PathBuf,
    r#ref: String,
    destroy_after_use: bool,
) -> Result<String> {
    let (tmp_path, tmpdir) = checkout(repo_dir, r#ref.clone())?;

    let out = (match target_type {
        DerivType::Package => gen_eval_package,
        DerivType::NixosConfiguration => gen_eval_nixos_configuration,
    })(tmp_path, target.clone(), system)
    .output()
    .context("Failed to run `nix eval`")?;
    if !out.status.success() {
        bail!(
            "Evaluation of '{target}' at '{}' failed ({}):\n{}",
            r#ref,
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let json = pretty_json(String::from_utf8(out.stdout)?)?;
    if destroy_after_use {
        trace!("Destroying '{}' after use", tmpdir.path().to_str().unwrap());
        tmpdir
            .close()
            .unwrap_or_else(|error| error!("Failed to close temp dir {}", error));
    } else {
        warn!("Temp dir '{}' left behind", tmpdir.path().to_str().unwrap())
    }

    Ok(json)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TargetDiffErr;

impl Display for TargetDiffErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "target versions differ")
    }
}

impl std::error::Error for TargetDiffErr {}

pub fn diff_target(
    target: String,
    target_type: DerivType,
    system: Option<String>,
    repo_dir: PathBuf,
    base_ref: String,
    head_ref: String,
    destroy_after_use: bool,
) -> Result<bool> {
    let rd = repo_dir.clone();
    let dau = destroy_after_use.clone();
    let tt = target_type.clone();
    let tg = target.clone();
    let sy = system.clone();
    let br = base_ref.clone();
    let hr = head_ref.clone();

    let handle_base = thread::spawn(move || eval_one_target(tg, tt, sy, rd, br, dau));
    let handle_head = thread::spawn(move || {
        eval_one_target(target, target_type, system, repo_dir, hr, destroy_after_use)
    });

    let base_join = handle_base
        .join()
        .map_err(|_| anyhow!("Base evaluation thread panicked"))?;
    let head_join = handle_head
        .join()
        .map_err(|_| anyhow!("Head evaluation thread panicked"))?;

    // The target may not exist on base yet
    let base_attrpath = base_join.unwrap_or_else(|err| {
        warn!("Base evaluation failed, treating target as new: {err:#}");
        String::from("{}")
    });
    let head_attrpath = head_join.context("Head derivation failed to evaluate")?;

    if base_attrpath == head_attrpath {
        info!("There are no diffs");
        Ok(false)
    } else {
        log_diff(&base_ref, &head_ref, base_attrpath, head_attrpath);
        Ok(true)
    }
}
