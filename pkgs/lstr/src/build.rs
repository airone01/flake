use std::{
    path::Path,
    process::{Command, Stdio},
};

use anyhow::{Context as _, Result, bail};

use crate::deriv_type::DerivType;

fn gen_build_package(path: &Path, target: &str, system: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("build")
        .arg(format!(".#packages.{system}.{target}"))
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    cmd
}

fn gen_build_nixos_configuration(path: &Path, target: &str, _system: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("build")
        .arg(format!(
            ".#nixosConfigurations.{target}.config.system.build.toplevel"
        ))
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    cmd
}

fn gen_get_sys() -> Command {
    let mut cmd = Command::new("nix");
    cmd.arg("eval")
        .arg("--raw")
        .arg("--impure")
        .arg("--expr")
        .arg("builtins.currentSystem");
    cmd
}

pub fn build_target(
    system: Option<&str>,
    target: &str,
    target_type: &DerivType,
    repo_dir: &Path,
) -> Result<()> {
    let system = match system {
        Some(system) => system,
        None => {
            let out = gen_get_sys()
                .output()
                .context("Failed to run `nix eval` for the current system")?;
            if !out.status.success() {
                bail!(
                    "Could not determine the current system ({}):\n{}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            &String::from_utf8(out.stdout)?.trim().to_string()
        }
    };

    // stdout/stderr are inherited, so only exit status matters here
    let status = (match target_type {
        DerivType::Package => gen_build_package,
        DerivType::NixosConfiguration => gen_build_nixos_configuration,
    })(&repo_dir, target, system)
    .status()
    .context("Failed to run `nix build`")?;
    if !status.success() {
        bail!("Build of '{target}' failed ({status})");
    }

    Ok(())
}
