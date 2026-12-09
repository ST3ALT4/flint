mod cli;
mod config;
mod generator;
mod prompt;
mod registry;
mod scanner;

use anyhow::{bail, Context, Result};
use clap::Parser;
use cli::{Cli, Commands, InitArgs, PreviewArgs};
use console::style;
use generator::{
    collect_env, collect_packages, ensure_direnv_gitignored, generate_envrc, generate_flake_lock,
    git_tracked, merge_managed_block, merge_user_packages, render_flake, write_flake, FlakeOutcome,
    GitOutcome, LockOutcome,
};
use prompt::{
    auto_select, prompt_git_stage, prompt_overwrite_existing, prompt_selections, InitSelection,
};
use registry::print_supported_list;
use scanner::scan_project;
use std::fs;
use std::path::Path;

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        None => run_init(cli.init),
        Some(Commands::Init(args)) => run_init(args),
        Some(Commands::Preview(args)) => run_preview(args),
        Some(Commands::Config) => config::configure_interactive().map(|_| ()),
        Some(Commands::List) => {
            print_supported_list();
            Ok(())
        }
    }
}

fn resolve_target_dir(path: &Path) -> Result<std::path::PathBuf> {
    if !path.exists() {
        bail!("Target path does not exist: {}", path.display());
    }
    if !path.is_dir() {
        bail!("Target path is not a directory: {}", path.display());
    }
    fs::canonicalize(path)
        .with_context(|| format!("Failed to resolve target directory {}", path.display()))
}

fn warn_env_skipped() {
    eprintln!(
        "{} existing flake.nix does not use `managedEnv`; devShell env vars were skipped \
         (re-run with --force to regenerate it in the current layout; userPackages are kept)",
        style("Note:").yellow().bold()
    );
}

/// rustup downloads generic dynamically-linked toolchains, which NixOS cannot
/// run without nix-ld.
fn warn_rustup_on_nixos(selection: &InitSelection) {
    let uses_rustup = selection
        .managed
        .iter()
        .any(|sel| sel.toolchain_id == Some("rustup"));
    if uses_rustup && Path::new("/etc/NIXOS").exists() {
        eprintln!(
            "{} rustup-managed toolchains need `programs.nix-ld.enable = true;` on NixOS \
             (or pick the `nixpkgs` Rust toolchain)",
            style("Note:").yellow().bold()
        );
    }
}

fn run_preview(args: PreviewArgs) -> Result<()> {
    let target = resolve_target_dir(&args.path)?;
    let project_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("project");

    let cfg = config::resolve_run_config(!args.defaults && args.channel.is_none())?;
    let channel = args.channel.as_deref().unwrap_or(&cfg.nixpkgs_channel);
    let scan = scan_project(&target)?;

    println!(
        "{} {} ({} files scanned)",
        style("Project:").bold().cyan(),
        scan.root.display(),
        scan.scanned_files
    );

    if let Some(git) = &scan.git {
        println!(
            "{} repo root at {} (.gitignore: {})",
            style("Git:").bold().cyan(),
            git.repo_root.display(),
            if git.has_gitignore {
                "present"
            } else {
                "missing"
            }
        );
    } else {
        println!("{} not a git repository", style("Git:").bold().cyan());
    }

    if scan.languages.is_empty() {
        println!("\nNo supported languages detected.");
    } else {
        println!("\n{}", style("Detected languages:").bold().cyan());
        for lang in &scan.languages {
            let manifests = if lang.matched_manifests.is_empty() {
                "none".to_string()
            } else {
                lang.matched_manifests
                    .iter()
                    .map(|m| m.rel_path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let extras = if lang.extra_packages.is_empty() {
                String::new()
            } else {
                format!(", extras: [{}]", lang.extra_packages.join(", "))
            };
            println!(
                "  - {} ({} files) -> toolchain: {}, manifests: [{}]{}",
                lang.spec.display_name,
                lang.file_count,
                lang.recommended_toolchain,
                manifests,
                extras
            );
        }
    }

    if !scan.dev_tools.is_empty() {
        println!("\n{}", style("Detected dev tools:").bold().cyan());
        for tool in &scan.dev_tools {
            let source = if !tool.matched_manifests.is_empty() {
                tool.matched_manifests
                    .iter()
                    .map(|m| m.rel_path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                format!("{} files", tool.file_count)
            };
            println!(
                "  - {} -> packages: [{}] ({})",
                tool.spec.display_name,
                tool.spec.packages.join(", "),
                source
            );
        }
    }

    if scan.languages.is_empty() && scan.dev_tools.is_empty() && args.extra_packages.is_empty() {
        return Ok(());
    }

    let selection = if args.defaults {
        auto_select(&scan, &args.extra_packages)
    } else {
        prompt_selections(&scan, &args.extra_packages)?
    };

    if selection.managed.is_empty() && selection.user_packages.is_empty() {
        println!("\nNo languages, tools, or packages selected.");
        return Ok(());
    }

    let packages = collect_packages(&selection.managed);
    let env = collect_env(&selection.managed);
    let flake_path = target.join("flake.nix");
    let fresh = || {
        render_flake(
            project_name,
            channel,
            &packages,
            &env,
            &selection.user_packages,
        )
    };
    let preview = if flake_path.exists() {
        let existing = fs::read_to_string(&flake_path)?;
        match merge_managed_block(&existing, &packages, &env) {
            Some((merged, env_skipped)) => {
                if env_skipped {
                    warn_env_skipped();
                }
                merge_user_packages(&merged, &selection.user_packages)
            }
            None => fresh(),
        }
    } else {
        fresh()
    };
    warn_rustup_on_nixos(&selection);

    println!("\n{}", style("flake.nix preview:").bold().cyan());
    print!("{preview}");
    Ok(())
}

fn run_init(args: InitArgs) -> Result<()> {
    let target = resolve_target_dir(&args.path)?;
    let project_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("project");

    let cfg = config::resolve_run_config(!args.defaults && args.channel.is_none())?;
    let channel = args.channel.as_deref().unwrap_or(&cfg.nixpkgs_channel);
    let create_envrc = cfg.create_envrc && !args.no_envrc;
    let generate_lock = cfg.generate_lock && !args.no_lock;

    let scan = scan_project(&target)?;
    if scan.languages.is_empty() && scan.dev_tools.is_empty() && args.extra_packages.is_empty() {
        bail!(
            "No supported languages or dev tools detected in {}.",
            target.display()
        );
    }

    let selection = if args.defaults {
        auto_select(&scan, &args.extra_packages)
    } else {
        prompt_selections(&scan, &args.extra_packages)?
    };

    if selection.managed.is_empty() && selection.user_packages.is_empty() {
        println!("No languages, tools, or packages selected. Nothing to write.");
        return Ok(());
    }

    let packages = collect_packages(&selection.managed);
    let env = collect_env(&selection.managed);
    let flake_path = target.join("flake.nix");

    let outcome = write_flake(
        &flake_path,
        project_name,
        channel,
        &packages,
        &env,
        &selection.user_packages,
        args.force,
        prompt_overwrite_existing,
    )?;

    let action = match outcome {
        FlakeOutcome::Created => "Created",
        FlakeOutcome::UpdatedMarkers { .. } => "Updated managed packages in",
        FlakeOutcome::Overwritten => "Overwrote",
    };

    let pkg_summary = if packages.is_empty() {
        "none".to_string()
    } else {
        packages.join(", ")
    };
    println!(
        "{} {} (channel: {}, packages: {})",
        style(action).green().bold(),
        flake_path.display(),
        channel,
        pkg_summary
    );
    if !selection.user_packages.is_empty() {
        println!(
            "{} userPackages: {}",
            style("Included").green().bold(),
            selection.user_packages.join(", ")
        );
    }
    if !env.is_empty() {
        let names: Vec<&str> = env.keys().map(String::as_str).collect();
        if matches!(outcome, FlakeOutcome::UpdatedMarkers { env_skipped: true }) {
            warn_env_skipped();
        } else {
            println!(
                "{} devShell env: {}",
                style("Set").green().bold(),
                names.join(", ")
            );
        }
    }
    warn_rustup_on_nixos(&selection);

    if create_envrc {
        match generate_envrc(&target) {
            Ok(true) => {
                println!(
                    "{} created (with `use flake`)",
                    style(".envrc").green().bold()
                );
            }
            Ok(false) => {}
            Err(err) => {
                eprintln!("Failed to generate .envrc: {err}");
            }
        }
    }

    if !args.defaults {
        if let Some(git) = &scan.git {
            if prompt_git_stage()? {
                if create_envrc || target.join(".envrc").exists() {
                    match ensure_direnv_gitignored(&git.repo_root) {
                        Ok(true) => {
                            println!(
                                "{} added .direnv/ to {}",
                                style(".gitignore").green().bold(),
                                git.repo_root.join(".gitignore").display()
                            );
                        }
                        Ok(false) => {}
                        Err(err) => {
                            eprintln!(
                                "{} failed to update .gitignore: {err}",
                                style("Warning:").yellow().bold()
                            );
                        }
                    }
                }

                match git_tracked(&git.repo_root, &flake_path) {
                    GitOutcome::Tracked => {
                        println!(
                            "{} found, started tracking {}",
                            style(".git").green().bold(),
                            flake_path.display()
                        );
                    }
                    GitOutcome::GitError(err) => {
                        eprintln!("{} {err}", style("Warning:").yellow().bold());
                    }
                }
            }
        }
    }

    if generate_lock {
        match generate_flake_lock(&target) {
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
    }

    Ok(())
}
