use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "flint",
    version,
    about = "Detect project languages and generate a minimal Nix flake.nix"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    #[command(flatten)]
    pub init: InitArgs,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Scan the project directory and generate or update flake.nix (default)
    Init(InitArgs),
    /// Preview detected languages, dev tools, and the generated flake.nix without writing files
    Preview(PreviewArgs),
    /// Interactively configure global defaults in ~/.config/flint/config.toml
    Config,
    /// List all supported languages, toolchains, and dev tools
    List,
}

#[derive(Debug, Args)]
pub struct PreviewArgs {
    /// Directory to preview
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Accept all detected defaults without interactive prompts
    #[arg(short, long)]
    pub yes: bool,

    /// Add an extra nixpkgs package to userPackages (repeatable)
    #[arg(long = "pkg", value_name = "PACKAGE")]
    pub extra_packages: Vec<String>,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Target project directory
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Accept all detected defaults without interactive prompts
    #[arg(short, long)]
    pub yes: bool,

    /// Overwrite an existing flake.nix even if it has no flint markers
    #[arg(long)]
    pub force: bool,

    /// Add an extra nixpkgs package to userPackages (repeatable)
    #[arg(long = "pkg", value_name = "PACKAGE")]
    pub extra_packages: Vec<String>,

    /// Skip creating .envrc for this run
    #[arg(long)]
    pub no_envrc: bool,

    /// Skip running `nix flake lock` for this run
    #[arg(long)]
    pub no_lock: bool,
}
