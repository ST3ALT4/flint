use crate::prompt::Selection;
use anyhow::{bail, Context, Result};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

pub const MANAGED_START: &str = "# flint:managed-start";
pub const MANAGED_END: &str = "# flint:managed-end";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlakeOutcome {
    Created,
    UpdatedMarkers,
    Overwritten,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitOutcome {
    Tracked,
    GitError(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockOutcome {
    Generated,
    NixNotFound,
    Failed(String),
}

/// Resolves a configured channel or flake reference into a `nixpkgs.url` value.
pub fn nixpkgs_url(channel: &str) -> String {
    let trimmed = channel.trim();
    if trimmed.is_empty() || trimmed == "nixpkgs" || trimmed == "system" {
        "nixpkgs".to_string()
    } else if trimmed.contains(':') || trimmed.contains('/') {
        trimmed.to_string()
    } else {
        format!("github:NixOS/nixpkgs/{trimmed}")
    }
}

/// Collects, deduplicates, and sorts nixpkgs package names from all selections.
pub fn collect_packages(selections: &[Selection]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for sel in selections {
        for &pkg in sel.toolchain.packages {
            set.insert(pkg.to_string());
        }
        for &pkg in &sel.extra_packages {
            set.insert(pkg.to_string());
        }
    }
    set.into_iter().collect()
}

fn format_managed_block(indent: &str, packages: &[String]) -> String {
    let mut lines = Vec::new();
    lines.push(format!("{indent}{MANAGED_START}"));
    lines.push(format!("{indent}managedPackages = with pkgs; ["));
    for pkg in packages {
        lines.push(format!("{indent}  {pkg}"));
    }
    lines.push(format!("{indent}];"));
    lines.push(format!("{indent}{MANAGED_END}"));
    lines.join("\n")
}

/// Renders a fresh, minimal flake.nix using nixpkgs + flake-utils.
pub fn render_flake(project_name: &str, channel: &str, packages: &[String]) -> String {
    let managed_block = format_managed_block("        ", packages);
    let escaped_name = project_name.replace('\\', "\\\\").replace('"', "\\\"");
    let nixpkgs_input_url = nixpkgs_url(channel);
    format!(
        r#"{{
  description = "{escaped_name} dev environment";

  inputs = {{
    nixpkgs.url = "{nixpkgs_input_url}";
    flake-utils.url = "github:numtide/flake-utils";
  }};

  outputs = {{ self, nixpkgs, flake-utils }}:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${{system}};

{managed_block}

        # Add your own packages here; flint will preserve this list on re-runs.
        userPackages = with pkgs; [
        ];
      in
      {{
        devShells.default = pkgs.mkShell {{
          packages = managedPackages ++ userPackages;
        }};
      }});
}}
"#
    )
}

/// Replaces only the `# flint:managed-start` ... `# flint:managed-end`
/// block in an existing `flake.nix`, preserving `userPackages` and custom edits.
pub fn merge_managed_block(existing: &str, packages: &[String]) -> Option<String> {
    let start_idx = existing.find(MANAGED_START)?;
    let end_idx = existing.find(MANAGED_END)?;
    if end_idx <= start_idx {
        return None;
    }

    let line_start = existing[..start_idx]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let indent = &existing[line_start..start_idx];
    if !indent.chars().all(|c| c == ' ' || c == '\t') {
        return None;
    }

    let block_end = existing[end_idx..]
        .find('\n')
        .map(|offset| end_idx + offset)
        .unwrap_or(existing.len());

    let replacement = format_managed_block(indent, packages);
    let mut updated = String::with_capacity(existing.len() + replacement.len());
    updated.push_str(&existing[..line_start]);
    updated.push_str(&replacement);
    updated.push_str(&existing[block_end..]);
    Some(updated)
}

/// Writes or updates `flake.nix`
pub fn write_flake(
    flake_path: &Path,
    project_name: &str,
    channel: &str,
    packages: &[String],
    force_overwrite: bool,
    confirm_overwrite: impl FnOnce(&Path) -> Result<bool>,
) -> Result<FlakeOutcome> {
    let (content, flake_mode) = if flake_path.exists() {
        let existing = fs::read_to_string(flake_path)
            .with_context(|| format!("Failed to read existing {}", flake_path.display()))?;
        if let Some(merged) = merge_managed_block(&existing, packages) {
            (merged, FlakeOutcome::UpdatedMarkers)
        } else if force_overwrite || confirm_overwrite(flake_path)? {
            (
                render_flake(project_name, channel, packages),
                FlakeOutcome::Overwritten,
            )
        } else {
            bail!(
                "Aborted: {} exists without flint markers (use --force to overwrite)",
                flake_path.display()
            );
        }
    } else {
        (
            render_flake(project_name, channel, packages),
            FlakeOutcome::Created,
        )
    };

    if let Some(parent) = flake_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(flake_path, content)
        .with_context(|| format!("Failed to write {}", flake_path.display()))?;

    Ok(flake_mode)
}

pub fn generate_envrc(flake_path: &Path) -> Result<bool> {
    let mut envrc_created = false;
    let envrc_dir = flake_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let envrc_path = envrc_dir.join(".envrc");
    if !envrc_path.exists() {
        fs::write(&envrc_path, "use flake\n")
            .with_context(|| format!("Failed to write {}", envrc_path.display()))?;
        envrc_created = true;
    }

    Ok(envrc_created)
}

// If the project is tracked by git it needs to track flake.nix first before
// flake.lock is generated and also add .direnv in .gitignore
pub fn git_tracked(dir: &Path) -> GitOutcome {
    // maybe have a struct in scanner which will detect the .git/
    // and we dont have to search for dir here again
    match Command::new("git")
        .args(["add", "flake.nix"])
        .current_dir(dir)
        .output()
    {
        Ok(output) if output.status.success() => GitOutcome::Tracked,
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let message = if stderr.is_empty() {
                format!("`git add flake.lock` exited with status {}", output.status)
            } else {
                stderr
            };
            GitOutcome::GitError(message)
        }
        Err(err) => GitOutcome::GitError(err.to_string()),
    }
}

/// Runs `nix flake lock` in `dir` to generate or update `flake.lock`.
pub fn generate_flake_lock(dir: &Path) -> LockOutcome {
    match Command::new("nix")
        .args(["flake", "lock"])
        .current_dir(dir)
        .output()
    {
        Ok(output) if output.status.success() => LockOutcome::Generated,
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let message = if stderr.is_empty() {
                format!("`nix flake lock` exited with status {}", output.status)
            } else {
                stderr
            };
            LockOutcome::Failed(message)
        }
        Err(err) if err.kind() == ErrorKind::NotFound => LockOutcome::NixNotFound,
        Err(err) => LockOutcome::Failed(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn renders_project_name_description_and_preserves_user_packages() {
        let tmp = TempDir::new().unwrap();
        let flake_path = tmp.path().join("flake.nix");
        let packages = vec!["python3".to_string(), "uv".to_string()];

        let outcome = write_flake(
            &flake_path,
            "my-app",
            "nixos-unstable",
            &packages,
            false,
            |_| Ok(false),
        )
        .unwrap();
        assert_eq!(outcome, FlakeOutcome::Created);

        let initial = fs::read_to_string(&flake_path).unwrap();
        assert!(initial.contains("description = \"my-app dev environment\";"));
        assert!(initial.contains("flake-utils.url = \"github:numtide/flake-utils\";"));
        assert_eq!(
            fs::read_to_string(tmp.path().join(".envrc")).unwrap(),
            "use flake\n"
        );

        let customized = initial
            .replace(
                "userPackages = with pkgs; [\n        ];",
                "userPackages = with pkgs; [\n          ripgrep\n        ];",
            )
            .replace(
                "packages = managedPackages ++ userPackages;",
                "packages = managedPackages ++ userPackages;\n          shellHook = \"echo ready\";",
            );
        fs::write(&flake_path, customized).unwrap();

        let next_packages = vec!["go".to_string(), "gopls".to_string(), "uv".to_string()];
        let outcome2 = write_flake(
            &flake_path,
            "my-app",
            "nixos-unstable",
            &next_packages,
            false,
            |_| Ok(false),
        )
        .unwrap();
        assert_eq!(outcome2, FlakeOutcome::UpdatedMarkers);

        let updated = fs::read_to_string(&flake_path).unwrap();
        assert!(updated.contains("gopls"));
        assert!(updated.contains("uv"));
        assert!(updated.contains("ripgrep"));
        assert!(updated.contains("shellHook = \"echo ready\";"));
    }

    #[test]
    fn resolves_system_nixpkgs_and_channel_urls() {
        assert_eq!(nixpkgs_url("nixpkgs"), "nixpkgs");
        assert_eq!(nixpkgs_url("system"), "nixpkgs");
        assert_eq!(nixpkgs_url(""), "nixpkgs");
        assert_eq!(nixpkgs_url("flake:nixpkgs"), "flake:nixpkgs");
        assert_eq!(
            nixpkgs_url("nixos-unstable"),
            "github:NixOS/nixpkgs/nixos-unstable"
        );
        assert_eq!(
            nixpkgs_url("github:NixOS/nixpkgs/nixos-25.05"),
            "github:NixOS/nixpkgs/nixos-25.05"
        );

        let rendered = render_flake("my-app", "nixpkgs", &["rustup".to_string()]);
        assert!(rendered.contains("nixpkgs.url = \"nixpkgs\";"));
    }
}
