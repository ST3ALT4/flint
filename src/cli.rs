use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "flint",
    version,
    about = "Detect project languages and generate a minimal Nix flake.nix"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Scan the current directory and generate or update flake.nix
    Init(InitArgs),
    /// Interactively configure global defaults in ~/.config/flint/config.toml
    Config,
    /// List all supported languages and toolchain options
    List,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Print the generated flake.nix to stdout without writing files
    #[arg(long)]
    pub dry_run: bool,

    /// Skip creating .envrc (created with `use flake` by default if missing)
    #[arg(long)]
    pub no_envrc: bool,

    /// Skip generating flake.lock via `nix flake lock`
    #[arg(long)]
    pub no_lock: bool,

    /// Overwrite an existing flake.nix even if it has no flint markers
    #[arg(long)]
    pub force: bool,
}
