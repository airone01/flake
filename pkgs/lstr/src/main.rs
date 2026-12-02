pub mod build;
pub mod deriv_type;
pub mod diff;
pub mod git;
pub mod target;
pub mod targets;

use std::{
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::ExitCode,
    str::FromStr,
};

use anyhow::{Result, anyhow};
use clap::{Parser, Subcommand};
use log::{error, trace};

use crate::{
    build::build_target,
    deriv_type::DerivType,
    target::{TargetDiffErr, diff_target},
    targets::diff_available_targets,
};

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    #[command(
        arg_required_else_help = true,
        about = "Diffs the evaluation of a target",
        after_help = "Returns whether the target should be built."
    )]
    DiffTarget {
        #[arg(value_name = "TYPE", help = "Target type")]
        target_type: OsString,
        #[arg(value_name = "TARGET", help = "Target name")]
        target: OsString,
        #[arg(value_name = "REF", help = "Base ref")]
        base: Option<OsString>,
        #[arg(value_name = "REF", help = "Head ref")]
        head: Option<OsString>,
        #[arg(last = true, help = "Repo path")]
        path: Option<OsString>,
    },
    #[command(
        arg_required_else_help = true,
        about = "Diffs the list of available targets",
        after_help = "Returns the JSON of targets that should be built."
    )]
    DiffAvailableTargets {
        #[arg(value_name = "REF", help = "Base ref")]
        base: Option<OsString>,
        #[arg(value_name = "REF", help = "Head ref")]
        head: Option<OsString>,
        #[arg(last = true, help = "Repo path")]
        path: Option<OsString>,
        #[arg(long, help = "Output a GitHub Actions matrix instead of the raw targets")]
        ci: bool,
    },
    #[command(arg_required_else_help = true, about = "Builds a target")]
    BuildTarget {
        #[arg(value_name = "TYPE", help = "Target type")]
        target_type: OsString,
        #[arg(value_name = "TARGET", help = "Target name")]
        target: OsString,
        #[arg(
            value_name = "SYSTEM",
            help = "Nix system, if target is a package",
            long = "system",
            short = 's'
        )]
        system: Option<OsString>,
        #[arg(last = true, help = "Repo path")]
        path: Option<OsString>,
    },
}

const EXIT_NEEDS_REBUILD: u8 = 10;

fn main() -> ExitCode {
    colog::init();
    let args = Cli::try_parse().unwrap_or_else(|error| error.exit());

    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) if err.is::<TargetDiffErr>() => ExitCode::from(EXIT_NEEDS_REBUILD),
        Err(err) => {
            error!("{err:#}");
            ExitCode::FAILURE
        }
    }
}

fn utf8(arg: OsString, name: &str) -> Result<String> {
    arg.into_string()
        .map_err(|_| anyhow!("{name} is not valid UTF-8"))
}

fn ref_or(arg: Option<OsString>, name: &str, default: &str) -> Result<String> {
    arg.map(|a| utf8(a, name))
        .transpose()
        .map(|r| r.unwrap_or_else(|| default.to_string()))
}

fn deriv_type(arg: &OsStr) -> Result<DerivType> {
    let s = arg.to_str().unwrap_or("package");
    DerivType::from_str(s).map_err(|_| anyhow!("Unknown target type '{s}'"))
}

fn run(args: Cli) -> Result<()> {
    match args.command {
        Commands::DiffTarget {
            target_type,
            target,
            mut base,
            mut head,
            mut path,
        } => {
            if path.is_none() {
                path = head;
                head = None;
                if path.is_none() {
                    path = base;
                    base = None;
                }
            }
            let base = ref_or(base, "Base ref", "main")?;
            let head = ref_or(head, "Head ref", "HEAD")?;
            let path = PathBuf::from(path.unwrap_or_default());
            trace!(
                "Evaluating diff with base {base} and head {head} at '{}'",
                path.display()
            );
            diff_target(
                utf8(target, "Target")?,
                deriv_type(&target_type)?,
                path,
                base,
                head,
                true,
            )
        }
        Commands::DiffAvailableTargets {
            mut base,
            mut head,
            mut path,
            ci,
        } => {
            if path.is_none() {
                path = head;
                head = None;
                if path.is_none() {
                    path = base;
                    base = None;
                }
            }
            let base = ref_or(base, "Base ref", "main")?;
            let head = ref_or(head, "Head ref", "HEAD")?;
            let path = PathBuf::from(path.unwrap_or_default());
            trace!(
                "Evaluating diff with base {base} and head {head} at '{}'.",
                path.display()
            );
            diff_available_targets(path, base, head, true, ci)
        }
        Commands::BuildTarget {
            target_type,
            target,
            path,
            system,
        } => {
            build_target(
                system.map(|s| utf8(s, "System")).transpose()?,
                utf8(target, "Target")?,
                deriv_type(&target_type)?,
                PathBuf::from(path.unwrap_or_default()),
            )
        }
    }
}
