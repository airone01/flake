use std::{
    fs::File,
    io::Write as _,
    path::Path,
    process::{Command, Stdio},
};

use anyhow::{Context as _, Result, bail};

use crate::deriv_type::DerivType;

fn gen_build_package(path: &Path, target: &str, system: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("build")
        .arg("--no-link")
        .arg(format!(".#packages.{system}.{target}"));
    cmd
}

fn gen_build_check(path: &Path, target: &str, system: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("build")
        .arg("--no-link")
        .arg(format!(".#checks.{system}.{target}"));
    cmd
}

fn gen_build_nixos_configuration(path: &Path, target: &str, _system: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("build")
        .arg("--no-link")
        .arg(format!(
            ".#nixosConfigurations.{target}.config.system.build.toplevel"
        ));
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
    log: Option<&File>,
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

    let mut cmd = (match target_type {
        DerivType::Package => gen_build_package,
        DerivType::NixosConfiguration => gen_build_nixos_configuration,
        DerivType::Check => gen_build_check,
    })(repo_dir, target, system);

    // Output goes to the terminal or the log file, so only exit status matters here
    match log {
        Some(file) => cmd
            .arg("--log-format")
            .arg("raw")
            .stdout(Stdio::from(file.try_clone()?))
            .stderr(Stdio::from(file.try_clone()?)),
        None => cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit()),
    };
    let status = cmd.status().context("Failed to run `nix build`")?;
    if !status.success() {
        bail!("Build of '{target}' failed ({status})");
    }

    Ok(())
}

/// Builds an already evaluated derivation, without evaluating the flake again.
/// The log starts with the command, and says so when there was nothing to do:
/// `nix build` prints nothing when every output is already in the store.
pub fn build_drv(drv: &str, mut log: &File) -> Result<()> {
    let installable = format!("{drv}^*");
    writeln!(log, "$ nix build --no-link {installable}")?;
    let before = log.metadata()?.len();

    let status = Command::new("nix")
        .args(["build", "--no-link", "--log-format", "raw"])
        .arg(&installable)
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log.try_clone()?))
        .status()
        .context("Failed to run `nix build`")?;
    if !status.success() {
        bail!("Build of '{drv}' failed ({status})");
    }

    if log.metadata()?.len() == before {
        writeln!(
            log,
            "Nothing to build: every output was already in the store."
        )?;
    }
    Ok(())
}
