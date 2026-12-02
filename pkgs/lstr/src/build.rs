use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

use anyhow::{Context as _, Result, bail};

use crate::deriv_type::DerivType;

fn gen_build(path: PathBuf, target_type: DerivType, system: String, target: String) -> Command {
    let mut cmd = Command::new("nix");
    cmd.current_dir(path)
        .arg("build")
        .arg(format!(".#{}.{system}.{target}", target_type.as_str()))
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
    system: Option<String>,
    target: String,
    target_type: DerivType,
    repo_dir: PathBuf,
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
            String::from_utf8(out.stdout)?.trim().to_string()
        }
    };

    // stdout/stderr are inherited, so only exit status matters here
    let status = gen_build(repo_dir, target_type, system, target.clone())
        .status()
        .context("Failed to run `nix build`")?;
    if !status.success() {
        bail!("Build of '{target}' failed ({status})");
    }

    Ok(())
}
