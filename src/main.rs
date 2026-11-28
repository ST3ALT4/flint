mod cli;
mod config;
mod generator;
mod prompt;
mod registry;
mod scanner;

use anyhow::{bail, Context, Result};
use clap::Parser;
use cli::{Cli, Commands, InitArgs};
use console::style;
use generator::{
    collect_packages, generate_envrc, generate_flake_lock, git_tracked, merge_managed_block,
    render_flake, write_flake, FlakeOutcome, GitOutcome, LockOutcome,
};
use prompt::{prompt_overwrite_existing, prompt_selections};
use registry::print_supported_list;
use scanner::scan_project;
use std::env;
use std::fs;

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Config => config::configure_interactive().map(|_| ()),
        Commands::List => {
            print_supported_list();
            Ok(())
        }
        Commands::Init(args) => run_init(args),
    }
}

fn run_init(args: InitArgs) -> Result<()> {
    let cwd = env::current_dir().context("Failed to determine current working directory")?;
    let project_name = cwd
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("project");

    let cfg = config::load_or_init(true)?;
    let channel = &cfg.nixpkgs_channel;

    let detected = scan_project(&cwd)?;
    if detected.is_empty() {
        bail!("No supported languages detected in {}.", cwd.display());
    }

    let selections = prompt_selections(&detected)?;
    if selections.is_empty() {
        println!("No languages selected. Nothing to write.");
        return Ok(());
    }

    let packages = collect_packages(&selections);
    let flake_path = cwd.join("flake.nix");

    if args.dry_run {
        let preview = if flake_path.exists() {
            let existing = fs::read_to_string(&flake_path)?;
            merge_managed_block(&existing, &packages)
                .unwrap_or_else(|| render_flake(project_name, channel, &packages))
        } else {
            render_flake(project_name, channel, &packages)
        };
        print!("{preview}");
        return Ok(());
    }

    let outcome = write_flake(
        &flake_path,
        project_name,
        channel,
        &packages,
        args.force,
        prompt_overwrite_existing,
    )?;

    let action = match outcome {
        FlakeOutcome::Created => "Created",
        FlakeOutcome::UpdatedMarkers => "Updated managed packages in",
        FlakeOutcome::Overwritten => "Overwrote",
    };

    println!(
        "{} {} (channel: {}, packages: {})",
        style(action).green().bold(),
        flake_path.display(),
        channel,
        packages.join(", ")
    );

    match generate_envrc(&cwd) {
        Ok(_) => {
            println!(
                "{} created (with `use flake`)",
                style(".envrc").green().bold()
            );
        }
        Err(err) => {
            eprintln!("Failed to generate .envrc: {}", err);
        }
    }

    match git_tracked(&cwd) {
        GitOutcome::Tracked => {
            println!(
                "{} found, started tracking flake.nix",
                style(".git").green().bold()
            );
        }
        GitOutcome::GitError(err) => {
            eprint!("{}: {err}", style("Warning:").yellow().bold());
        }
    }

    match generate_flake_lock(&cwd) {
        LockOutcome::Generated => {
            println!("{} flake.lock", style("Generated").green().bold());
        }
        LockOutcome::NixNotFound => {
            eprintln!(
                "{} `nix` not found in PATH; skipped generating flake.lock",
                style("Warning:").yellow().bold()
            );
        }
        LockOutcome::Failed(err) => {
            eprintln!(
                "{} failed to generate flake.lock: {err}",
                style("Warning:").yellow().bold()
            );
        }
    }

    Ok(())
}
