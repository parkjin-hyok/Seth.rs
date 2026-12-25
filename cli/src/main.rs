//! Seth CLI control plane: run, validate, workspace.

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "seth", version, about = "Seth.rs orchestration CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Validate engagement configuration.
    Validate,
    /// Run an engagement.
    Run,
    /// Inspect workspace state.
    Workspace,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();
    let cli = Cli::parse();
    match cli.command {
        Commands::Validate => tracing::info!("validate: not yet implemented"),
        Commands::Run => tracing::info!("run: not yet implemented"),
        Commands::Workspace => tracing::info!("workspace: not yet implemented"),
    }
    Ok(())
}