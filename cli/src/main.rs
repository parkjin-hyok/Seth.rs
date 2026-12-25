//! Seth CLI control plane: validate, run, workspace.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use seth_core::config::EngagementConfig;

#[derive(Parser)]
#[command(name = "seth", version, about = "Seth.rs orchestration CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Validate an engagement file. Touches no target.
    Validate {
        #[arg(long)]
        config: PathBuf,
    },
    /// Validate, then start an engagement (not implemented yet; roadmap M3).
    Run {
        #[arg(long)]
        config: PathBuf,
    },
    /// Inspect the engagement workspace (not implemented yet).
    Workspace {
        #[arg(long)]
        config: PathBuf,
    },
}

fn load(path: &Path) -> Result<EngagementConfig> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_yaml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Loads and validates, printing every error. Returns the config only when it is valid.
fn load_valid(path: &Path) -> Result<EngagementConfig> {
    let config = load(path)?;
    match config.to_policy() {
        Ok(_) => Ok(config),
        Err(errors) => {
            for error in &errors {
                eprintln!("  - {error}");
            }
            bail!("{} validation error(s) in {}", errors.len(), path.display())
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Commands::Validate { config } => {
            let loaded = load_valid(&config)?;
            println!(
                "ok: engagement {:?} is valid ({} allowed target(s), {} approval rule(s))",
                loaded.engagement,
                loaded.scope.allowed_targets.len(),
                loaded.approvals.rules.len()
            );
            Ok(())
        }
        Commands::Run { config } => {
            load_valid(&config)?;
            bail!("run: engagement execution is not implemented yet (roadmap M3)")
        }
        Commands::Workspace { .. } => {
            bail!("workspace: not implemented yet")
        }
    }
}