pub mod build;
pub mod deriv_type;
pub mod diff;
pub mod drvs;
pub mod git;
pub mod server;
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
use serde_json::json;

use crate::{
    build::build_target,
    deriv_type::DerivType,
    target::{TargetDiffErr, diff_target},
    targets::{ci_item, diff_available_targets},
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
    Changed {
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
        #[arg(
            value_name = "SYSTEM",
            help = "Nix system, if target is a package",
            long = "system",
            short = 's'
        )]
        system: Option<OsString>,
        #[arg(
            long,
            help = "Output a JSON status instead of exiting with 10 on changes"
        )]
        ci: bool,
    },
    #[command(
        arg_required_else_help = true,
        about = "Diffs the list of available targets",
        after_help = "Returns the JSON of targets that should be built."
    )]
    List {
        #[arg(value_name = "REF", help = "Base ref")]
        base: Option<OsString>,
        #[arg(value_name = "REF", help = "Head ref")]
        head: Option<OsString>,
        #[arg(last = true, help = "Repo path")]
        path: Option<OsString>,
        #[arg(
            long,
            help = "Output a GitHub Actions matrix instead of the raw targets"
        )]
        ci: bool,
    },
    #[command(arg_required_else_help = true, about = "Builds a target")]
    Build {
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
    #[command(
        arg_required_else_help = true,
        about = "Runs a CI server for GitHub webhooks",
        after_help = "Builds changed targets of PRs and pushes, and reports commit statuses."
    )]
    Serve {
        #[arg(long, help = "GitHub repository, as owner/name")]
        repo: String,
        #[arg(long, help = "Clone URL [default: https://github.com/<repo>.git]")]
        url: Option<String>,
        #[arg(long, default_value = "main", help = "Branch whose pushes are built")]
        branch: String,
        #[arg(long, default_value = "127.0.0.1:8433", help = "Address to listen on")]
        listen: String,
        #[arg(long, help = "Directory for the mirror, job state and logs")]
        state_dir: PathBuf,
        #[arg(long, help = "File containing the webhook secret")]
        webhook_secret_file: PathBuf,
        #[arg(
            long,
            help = "File containing a GitHub token with commit statuses write access. Without it, statuses are only logged"
        )]
        token_file: Option<PathBuf>,
        #[arg(long, default_value_t = 1, help = "Jobs to run in parallel")]
        jobs: usize,
        #[arg(
            long,
            help = "Public base URL, used to link build logs and for GitHub sign-in"
        )]
        public_url: Option<String>,
        #[arg(
            long,
            requires = "github_client_secret_file",
            help = "Client ID of the GitHub OAuth app used for signing in"
        )]
        github_client_id: Option<String>,
        #[arg(
            long,
            requires = "github_client_id",
            help = "File containing the GitHub OAuth app's client secret"
        )]
        github_client_secret_file: Option<PathBuf>,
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
        Commands::Changed {
            target_type,
            target,
            mut base,
            mut head,
            mut path,
            system,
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
                "Evaluating diff with base {base} and head {head} at '{}'",
                path.display()
            );
            let target = utf8(target, "Target")?;
            let target_type = deriv_type(&target_type)?;
            let system = system.map(|s| utf8(s, "System")).transpose()?;

            let changed = diff_target(
                &target,
                &target_type,
                system.as_deref(),
                &path,
                &base,
                &head,
                true,
            )?;

            if ci {
                let mut item = ci_item(&target_type, &target, system.as_deref());
                item["needs_rebuild"] = json!(changed);
                println!("{item}");
            } else if changed {
                return Err(TargetDiffErr.into());
            }
            Ok(())
        }
        Commands::List {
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
            diff_available_targets(&path, &base, &head, true, ci)
        }
        Commands::Build {
            target_type,
            target,
            path,
            system,
        } => build_target(
            system.map(|s| utf8(s, "System")).transpose()?.as_deref(),
            &utf8(target, "Target")?,
            &deriv_type(&target_type)?,
            &PathBuf::from(path.unwrap_or_default()),
            None,
        ),
        Commands::Serve {
            repo,
            url,
            branch,
            listen,
            state_dir,
            webhook_secret_file,
            token_file,
            jobs,
            public_url,
            github_client_id,
            github_client_secret_file,
        } => server::serve(server::Config {
            url: url.unwrap_or_else(|| format!("https://github.com/{repo}.git")),
            repo,
            branch,
            listen,
            state_dir,
            secret: server::read_secret(&webhook_secret_file)?.into_bytes(),
            token: token_file.map(|f| server::read_secret(&f)).transpose()?,
            jobs,
            public_url,
            oauth: match (github_client_id, github_client_secret_file) {
                (Some(id), Some(file)) => Some((id, server::read_secret(&file)?)),
                _ => None,
            },
        }),
    }
}
