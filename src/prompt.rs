use crate::registry::ToolchainOption;
use crate::scanner::DetectedLanguage;
use anyhow::Result;
use console::style;
use dialoguer::{Confirm, MultiSelect, Select};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Selection {
    pub toolchain: &'static ToolchainOption,
    pub extra_packages: Vec<&'static str>,
}

/// Interactively confirms which detected languages to include and lets the user
/// pick the toolchain variant for each selected language.
pub fn prompt_selections(detected: &[DetectedLanguage]) -> Result<Vec<Selection>> {
    if detected.is_empty() {
        return Ok(Vec::new());
    }

    let items: Vec<String> = detected
        .iter()
        .map(|d| {
            let mut details = format!("{} ({} files", d.spec.display_name, d.file_count);
            if !d.matched_manifests.is_empty() {
                details.push_str(&format!(", manifests: {}", d.matched_manifests.join(", ")));
            }
            details.push(')');
            details
        })
        .collect();
    let defaults = vec![true; detected.len()];

    println!("{}", style("Detected project languages:").bold().cyan());
    let chosen_indices = MultiSelect::new()
        .with_prompt("Select languages to include in flake.nix (Space to toggle, Enter to confirm)")
        .items(&items)
        .defaults(&defaults)
        .interact()?;

    let mut selections = Vec::with_capacity(chosen_indices.len());
    for idx in chosen_indices {
        let lang = &detected[idx];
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

        selections.push(Selection {
            toolchain,
            extra_packages: lang.extra_packages.clone(),
        });
    }

    Ok(selections)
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
