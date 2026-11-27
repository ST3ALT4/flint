use anyhow::{Context, Result};
use dialoguer::{Confirm, Input, Select};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_CHANNEL: &str = "nixpkgs";
const CHANNEL_PRESETS: &[(&str, &str)] = &[
    ("nixpkgs", "nixpkgs (system)"),
    ("nixos-unstable", "nixos-unstable"),
    ("nixos-25.05", "nixos-25.05"),
    ("nixos-24.11", "nixos-24.11"),
    ("", "Custom branch/channel or URL..."),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    #[serde(default = "default_channel")]
    pub nixpkgs_channel: String,
    #[serde(default = "default_create_envrc")]
    pub create_envrc: bool,
    #[serde(default = "default_generate_lock")]
    pub generate_lock: bool,
}

fn default_channel() -> String {
    DEFAULT_CHANNEL.to_string()
}

fn default_create_envrc() -> bool {
    true
}

fn default_generate_lock() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            nixpkgs_channel: default_channel(),
            create_envrc: default_create_envrc(),
            generate_lock: default_generate_lock(),
        }
    }
}

/// Returns the global config file path (`$XDG_CONFIG_HOME/flint/config.toml`
/// or `$HOME/.config/flint/config.toml`).
pub fn config_path() -> Result<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Ok(PathBuf::from(xdg).join("flint").join("config.toml"));
        }
    }
    let home = env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .context("Could not determine HOME or XDG_CONFIG_HOME for global config")?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("flint")
        .join("config.toml"))
}

pub fn load_from(path: &Path) -> Result<Option<Config>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read config file {}", path.display()))?;
    let cfg: Config = toml::from_str(&raw)
        .with_context(|| format!("Failed to parse config file {}", path.display()))?;
    Ok(Some(cfg))
}

pub fn save_to(path: &Path, cfg: &Config) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create config dir {}", parent.display()))?;
    }
    let serialized = toml::to_string_pretty(cfg).context("Failed to serialize config")?;
    fs::write(path, serialized)
        .with_context(|| format!("Failed to write config file {}", path.display()))?;
    Ok(())
}

/// Loads global config if present; on first interactive run, prompts the user
/// to pick their preferred defaults and persists them for future runs.
pub fn load_or_init(interactive: bool) -> Result<Config> {
    let path = config_path()?;
    if let Some(cfg) = load_from(&path)? {
        return Ok(cfg);
    }
    if !interactive {
        return Ok(Config::default());
    }

    println!(
        "No global config found at {}. Let's set your defaults for future runs.",
        path.display()
    );
    let cfg = prompt_config(&Config::default())?;
    save_to(&path, &cfg)?;
    println!("Saved global config to {}\n", path.display());
    Ok(cfg)
}

/// Interactive `flint config` flow.
pub fn configure_interactive() -> Result<Config> {
    let path = config_path()?;
    let existing = load_from(&path)?.unwrap_or_default();
    let cfg = prompt_config(&existing)?;
    save_to(&path, &cfg)?;
    println!("Saved global config to {}", path.display());
    Ok(cfg)
}

fn prompt_config(current: &Config) -> Result<Config> {
    let labels: Vec<&str> = CHANNEL_PRESETS.iter().map(|(_, label)| *label).collect();
    let default_idx = CHANNEL_PRESETS
        .iter()
        .position(|(value, _)| !value.is_empty() && *value == current.nixpkgs_channel)
        .unwrap_or_else(|| {
            if current.nixpkgs_channel == "system" {
                0
            } else {
                CHANNEL_PRESETS.len() - 1
            }
        });

    let selection = Select::new()
        .with_prompt("Default nixpkgs source")
        .items(&labels)
        .default(default_idx)
        .interact()?;

    let nixpkgs_channel = if selection == CHANNEL_PRESETS.len() - 1 {
        Input::<String>::new()
            .with_prompt("Enter custom nixpkgs branch, channel, or flake URL")
            .default(current.nixpkgs_channel.clone())
            .interact_text()?
            .trim()
            .to_string()
    } else {
        CHANNEL_PRESETS[selection].0.to_string()
    };

    let create_envrc = Confirm::new()
        .with_prompt("Create .envrc (with `use flake`) by default when missing?")
        .default(current.create_envrc)
        .interact()?;

    let generate_lock = Confirm::new()
        .with_prompt("Generate flake.lock (via `nix flake lock`) by default?")
        .default(current.generate_lock)
        .interact()?;

    Ok(Config {
        nixpkgs_channel,
        create_envrc,
        generate_lock,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn config_roundtrip_works() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("flint").join("config.toml");
        let cfg = Config {
            nixpkgs_channel: "nixos-24.11".to_string(),
            create_envrc: false,
            generate_lock: false,
        };
        save_to(&path, &cfg).unwrap();
        let loaded = load_from(&path).unwrap().unwrap();
        assert_eq!(loaded, cfg);
    }

    #[test]
    fn default_config_uses_system_nixpkgs_and_generates_lock() {
        let cfg = Config::default();
        assert_eq!(cfg.nixpkgs_channel, "nixpkgs");
        assert!(cfg.create_envrc);
        assert!(cfg.generate_lock);
    }
}
