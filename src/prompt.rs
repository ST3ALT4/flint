use crate::registry::ToolchainOption;
use crate::scanner::{DetectedLanguage, DetectedTool, MatchedManifest, ScanResult};
use anyhow::Result;
use console::style;
use dialoguer::{Confirm, Input, MultiSelect, Select};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Selection {
    pub packages: Vec<&'static str>,
    pub env: Vec<(&'static str, &'static str)>,
    /// Toolchain id this selection came from (`None` for dev tools).
    pub toolchain_id: Option<&'static str>,
}

impl Selection {
    pub fn from_language(toolchain: &'static ToolchainOption, extra: &[&'static str]) -> Self {
        let mut packages = toolchain.packages.to_vec();
        for &pkg in extra {
            if !packages.contains(&pkg) {
                packages.push(pkg);
            }
        }
        Self {
            packages,
            env: toolchain.env.to_vec(),
            toolchain_id: Some(toolchain.id),
        }
    }

    pub fn from_tool(tool: &DetectedTool) -> Self {
        Self {
            packages: tool.spec.packages.to_vec(),
            env: Vec::new(),
            toolchain_id: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct InitSelection {
    pub managed: Vec<Selection>,
    pub user_packages: Vec<String>,
}

fn format_manifests(manifests: &[MatchedManifest]) -> String {
    let mut paths: Vec<&str> = Vec::new();
    for m in manifests {
        if !paths.contains(&m.rel_path.as_str()) {
            paths.push(m.rel_path.as_str());
        }
    }
    if paths.len() <= 3 {
        paths.join(", ")
    } else {
        format!("{}, +{} more", paths[..3].join(", "), paths.len() - 3)
    }
}

fn format_language_item(lang: &DetectedLanguage) -> String {
    let mut details = format!("{} ({} files", lang.spec.display_name, lang.file_count);
    if !lang.matched_manifests.is_empty() {
        details.push_str(&format!(
            ", manifests: {}",
            format_manifests(&lang.matched_manifests)
        ));
    }
    if !lang.extra_packages.is_empty() {
        details.push_str(&format!(", extras: {}", lang.extra_packages.join(", ")));
    }
    details.push(')');
    details
}

fn format_tool_item(tool: &DetectedTool) -> String {
    let source = if !tool.matched_manifests.is_empty() {
        format_manifests(&tool.matched_manifests)
    } else {
        format!("{} files", tool.file_count)
    };
    format!(
        "{} -> {} ({})",
        tool.spec.display_name,
        tool.spec.packages.join(", "),
        source
    )
}

pub fn parse_package_list(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in input.split(|c: char| c == ',' || c.is_whitespace()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !out.iter().any(|p| p == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn merge_extra_user_packages(cli_pkgs: &[String], prompted: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for pkg in cli_pkgs.iter().chain(prompted.iter()) {
        for token in parse_package_list(pkg) {
            if !out.contains(&token) {
                out.push(token);
            }
        }
    }
    out
}

/// Non-interactive selection used by `--yes`: picks all detected languages
/// (with their recommended toolchains), all detected dev tools, and CLI `--pkg` packages.
pub fn auto_select(scan: &ScanResult, cli_extra_packages: &[String]) -> InitSelection {
    let mut managed = Vec::with_capacity(scan.languages.len() + scan.dev_tools.len());
    for lang in &scan.languages {
        let toolchain = lang
            .spec
            .toolchains
            .iter()
            .find(|t| t.id == lang.recommended_toolchain)
            .unwrap_or(&lang.spec.toolchains[0]);
        managed.push(Selection::from_language(toolchain, &lang.extra_packages));
    }
    for tool in &scan.dev_tools {
        managed.push(Selection::from_tool(tool));
    }

    InitSelection {
        managed,
        user_packages: merge_extra_user_packages(cli_extra_packages, Vec::new()),
    }
}

/// Interactively confirms detected languages, toolchains, dev tools, and optional extra packages.
pub fn prompt_selections(
    scan: &ScanResult,
    cli_extra_packages: &[String],
) -> Result<InitSelection> {
    let mut managed = Vec::new();

    if !scan.languages.is_empty() {
        let items: Vec<String> = scan.languages.iter().map(format_language_item).collect();
        let defaults = vec![true; scan.languages.len()];

        println!("{}", style("Detected project languages:").bold().cyan());
        let chosen_indices = MultiSelect::new()
            .with_prompt(
                "Select languages to include in flake.nix (Space to toggle, Enter to confirm)",
            )
            .items(&items)
            .defaults(&defaults)
            .interact()?;

        for idx in chosen_indices {
            let lang = &scan.languages[idx];
            let toolchain = if lang.spec.toolchains.len() == 1 {
                &lang.spec.toolchains[0]
            } else {
                let labels: Vec<&str> = lang.spec.toolchains.iter().map(|t| t.label).collect();
                let default_tc_idx = lang
                    .spec
                    .toolchains
                    .iter()
                    .position(|t| t.id == lang.recommended_toolchain)
                    .unwrap_or(0);

                let picked = Select::new()
                    .with_prompt(format!("Choose toolchain for {}", lang.spec.display_name))
                    .items(&labels)
                    .default(default_tc_idx)
                    .interact()?;
                &lang.spec.toolchains[picked]
            };

            managed.push(Selection::from_language(toolchain, &lang.extra_packages));
        }
    }

    if !scan.dev_tools.is_empty() {
        let items: Vec<String> = scan.dev_tools.iter().map(format_tool_item).collect();
        let defaults = vec![true; scan.dev_tools.len()];

        println!("{}", style("Detected dev tools:").bold().cyan());
        let chosen_tools = MultiSelect::new()
            .with_prompt(
                "Select dev tools to include in flake.nix (Space to toggle, Enter to confirm)",
            )
            .items(&items)
            .defaults(&defaults)
            .interact()?;

        for idx in chosen_tools {
            managed.push(Selection::from_tool(&scan.dev_tools[idx]));
        }
    }

    let extra_raw: String = Input::new()
        .with_prompt(
            "Extra nixpkgs packages for userPackages (space/comma-separated, Enter to skip)",
        )
        .allow_empty(true)
        .interact_text()?;
    let prompted_pkgs = parse_package_list(&extra_raw);

    Ok(InitSelection {
        managed,
        user_packages: merge_extra_user_packages(cli_extra_packages, prompted_pkgs),
    })
}

pub fn prompt_overwrite_existing(path: &Path) -> Result<bool> {
    Ok(Confirm::new()
        .with_prompt(format!(
            "{} already exists without flint markers. Overwrite it?",
            path.display()
        ))
        .default(false)
        .interact()?)
}

pub fn prompt_git_stage() -> Result<bool> {
    Ok(Confirm::new()
        .with_prompt("Git repository detected. Stage flake.nix (and add .direnv/ to .gitignore)?")
        .default(false)
        .interact()?)
}
