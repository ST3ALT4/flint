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
        for &pkg in &sel.packages {
            set.insert(pkg.to_string());
        }
    }
    set.into_iter().collect()
}

fn format_pkg_ref(pkg: &str) -> String {
    if pkg.starts_with("pkgs.") || pkg.starts_with("inputs.") || pkg.starts_with('(') {
        pkg.to_string()
    } else {
        format!("pkgs.{pkg}")
    }
}

fn format_managed_block(indent: &str, packages: &[String]) -> String {
    let mut lines = Vec::new();
    lines.push(format!("{indent}{MANAGED_START}"));
    lines.push(format!("{indent}managedPackages = ["));
    for pkg in packages {
        lines.push(format!("{indent}  {}", format_pkg_ref(pkg)));
    }
    lines.push(format!("{indent}];"));
    lines.push(format!("{indent}{MANAGED_END}"));
    lines.join("\n")
}

fn format_user_packages_block(indent: &str, user_packages: &[String]) -> String {
    let mut lines = Vec::new();
    lines.push(format!("{indent}userPackages = ["));
    for pkg in user_packages {
        lines.push(format!("{indent}  {}", format_pkg_ref(pkg)));
    }
    lines.push(format!("{indent}];"));
    lines.join("\n")
}

/// Renders a fresh, minimal flake.nix using native `nixpkgs.lib.genAttrs`.
pub fn render_flake(
    project_name: &str,
    channel: &str,
    packages: &[String],
    user_packages: &[String],
) -> String {
    let managed_block = format_managed_block("          ", packages);
    let user_block = format_user_packages_block("          ", user_packages);
    let escaped_name = project_name.replace('\\', "\\\\").replace('"', "\\\"");
    let nixpkgs_input_url = nixpkgs_url(channel);
    format!(
        r#"{{
  description = "{escaped_name} dev environment";

  inputs = {{
    nixpkgs.url = "{nixpkgs_input_url}";
  }};

  outputs = {{ self, nixpkgs }}:
    let
      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
    in
    {{
      devShells = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${{system}};

{managed_block}

          # Add your own packages here; flint will preserve this list on re-runs.
{user_block}
        in
        {{
          default = pkgs.mkShell {{
            packages = managedPackages ++ userPackages;
          }};
        }});
    }};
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

/// Appends new packages to an existing `userPackages = [ ... ];` (or legacy
/// `userPackages = with pkgs; [ ... ];`) list without duplicating or removing
/// entries already present.
pub fn merge_user_packages(existing: &str, extra_packages: &[String]) -> String {
    if extra_packages.is_empty() {
        return existing.to_string();
    }

    let (header_idx, header_len, use_pkgs_prefix) =
        if let Some(idx) = existing.find("userPackages = [") {
            (idx, "userPackages = [".len(), true)
        } else if let Some(idx) = existing.find("userPackages = with pkgs; [") {
            (idx, "userPackages = with pkgs; [".len(), false)
        } else {
            return existing.to_string();
        };

    let line_start = existing[..header_idx]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let indent = &existing[line_start..header_idx];
    if !indent.chars().all(|c| c == ' ' || c == '\t') {
        return existing.to_string();
    }

    let open_bracket_idx = header_idx + header_len;
    let Some(rel_close) = existing[open_bracket_idx..].find("];") else {
        return existing.to_string();
    };
    let close_idx = open_bracket_idx + rel_close;
    let body = &existing[open_bracket_idx..close_idx];

    let existing_tokens: Vec<&str> = body.split_whitespace().collect();
    let to_add: Vec<String> = extra_packages
        .iter()
        .filter_map(|pkg| {
            if use_pkgs_prefix {
                let formatted = format_pkg_ref(pkg);
                if existing_tokens.contains(&pkg.as_str())
                    || existing_tokens.contains(&formatted.as_str())
                {
                    None
                } else {
                    Some(formatted)
                }
            } else if existing_tokens.contains(&pkg.as_str()) {
                None
            } else {
                Some(pkg.clone())
            }
        })
        .collect();
    if to_add.is_empty() {
        return existing.to_string();
    }

    let mut new_body = String::from(body);
    if !new_body.ends_with('\n') {
        new_body.push('\n');
    } else if new_body.ends_with(&format!("\n{indent}")) {
        // Trim trailing indent before ]; so we insert items cleanly and restore indent after.
        let new_len = new_body.len() - indent.len();
        new_body.truncate(new_len);
    }

    for pkg in to_add {
        new_body.push_str(&format!("{indent}  {pkg}\n"));
    }
    new_body.push_str(indent);

    let mut updated = String::with_capacity(existing.len() + new_body.len());
    updated.push_str(&existing[..open_bracket_idx]);
    updated.push_str(&new_body);
    updated.push_str(&existing[close_idx..]);
    updated
}

/// Writes or updates `flake.nix`.
pub fn write_flake(
    flake_path: &Path,
    project_name: &str,
    channel: &str,
    packages: &[String],
    user_packages: &[String],
    force_overwrite: bool,
    confirm_overwrite: impl FnOnce(&Path) -> Result<bool>,
) -> Result<FlakeOutcome> {
    let (content, flake_mode) = if flake_path.exists() {
        let existing = fs::read_to_string(flake_path)
            .with_context(|| format!("Failed to read existing {}", flake_path.display()))?;
        if let Some(merged) = merge_managed_block(&existing, packages) {
            (
                merge_user_packages(&merged, user_packages),
                FlakeOutcome::UpdatedMarkers,
            )
        } else if force_overwrite || confirm_overwrite(flake_path)? {
            (
                render_flake(project_name, channel, packages, user_packages),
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
            render_flake(project_name, channel, packages, user_packages),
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

pub fn generate_envrc(cwd: &Path) -> Result<bool> {
    let envrc_path = cwd.join(".envrc");
    if !envrc_path.exists() {
        fs::write(&envrc_path, "use flake\n")
            .with_context(|| format!("Failed to write {}", envrc_path.display()))?;
        return Ok(true);
    }
    Ok(false)
}

/// Ensures `.direnv/` is ignored in `<repo_root>/.gitignore`.
/// Returns `Ok(true)` if `.gitignore` was created or modified, `Ok(false)` if already ignored.
pub fn ensure_direnv_gitignored(repo_root: &Path) -> Result<bool> {
    let gitignore_path = repo_root.join(".gitignore");
    let existing = if gitignore_path.exists() {
        fs::read_to_string(&gitignore_path)
            .with_context(|| format!("Failed to read {}", gitignore_path.display()))?
    } else {
        String::new()
    };

    let already_ignored = existing.lines().any(|line| {
        let trimmed = line.trim();
        matches!(trimmed, ".direnv" | ".direnv/" | "/.direnv" | "/.direnv/")
    });
    if already_ignored {
        return Ok(false);
    }

    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(".direnv/\n");
    fs::write(&gitignore_path, updated)
        .with_context(|| format!("Failed to write {}", gitignore_path.display()))?;
    Ok(true)
}

/// Stages `flake.nix` inside `repo_root` so Nix flakes can evaluate untracked files in git repos.
pub fn git_tracked(repo_root: &Path, flake_path: &Path) -> GitOutcome {
    let canon_repo = fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let canon_flake = fs::canonicalize(flake_path).unwrap_or_else(|_| flake_path.to_path_buf());
    let target = canon_flake
        .strip_prefix(&canon_repo)
        .unwrap_or(&canon_flake);

    match Command::new("git")
        .arg("add")
        .arg(target)
        .current_dir(&canon_repo)
        .output()
    {
        Ok(output) if output.status.success() => GitOutcome::Tracked,
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let message = if stderr.is_empty() {
                format!(
                    "`git add {}` exited with status {}",
                    target.display(),
                    output.status
                )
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
            &[],
            false,
            |_| Ok(false),
        )
        .unwrap();

        assert!(generate_envrc(tmp.path()).unwrap());
        assert!(!generate_envrc(tmp.path()).unwrap());
        assert_eq!(outcome, FlakeOutcome::Created);

        let initial = fs::read_to_string(&flake_path).unwrap();
        assert!(initial.contains("description = \"my-app dev environment\";"));
        assert!(initial.contains("nixpkgs.lib.genAttrs"));
        assert_eq!(
            fs::read_to_string(tmp.path().join(".envrc")).unwrap(),
            "use flake\n"
        );

        let customized = initial
            .replace(
                "userPackages = [\n          ];",
                "userPackages = [\n            pkgs.ripgrep\n          ];",
            )
            .replace(
                "packages = managedPackages ++ userPackages;",
                "packages = managedPackages ++ userPackages;\n            shellHook = \"echo ready\";",
            );
        fs::write(&flake_path, customized).unwrap();

        let next_packages = vec!["go".to_string(), "gopls".to_string(), "uv".to_string()];
        let extra_user = vec!["ripgrep".to_string(), "fd".to_string()];
        let outcome2 = write_flake(
            &flake_path,
            "my-app",
            "nixos-unstable",
            &next_packages,
            &extra_user,
            false,
            |_| Ok(false),
        )
        .unwrap();
        assert_eq!(outcome2, FlakeOutcome::UpdatedMarkers);

        let updated = fs::read_to_string(&flake_path).unwrap();
        assert!(updated.contains("pkgs.gopls"));
        assert!(updated.contains("pkgs.uv"));
        assert_eq!(updated.matches("ripgrep").count(), 1);
        assert!(updated.contains("pkgs.fd"));
        assert!(updated.contains("shellHook = \"echo ready\";"));
    }

    #[test]
    fn formats_pkg_refs_and_nested_attributes() {
        assert_eq!(format_pkg_ref("clang"), "pkgs.clang");
        assert_eq!(
            format_pkg_ref("llvmPackages.mlir"),
            "pkgs.llvmPackages.mlir"
        );
        assert_eq!(
            format_pkg_ref("pkgs.llvmPackages.libllvm"),
            "pkgs.llvmPackages.libllvm"
        );
        assert_eq!(
            format_pkg_ref("inputs.fenix.packages.${system}.stable.toolchain"),
            "inputs.fenix.packages.${system}.stable.toolchain"
        );
        assert_eq!(
            format_pkg_ref("(python3.withPackages (p: [ p.numpy ]))"),
            "(python3.withPackages (p: [ p.numpy ]))"
        );

        let rendered = render_flake(
            "mlir-app",
            "nixos-unstable",
            &["clang".to_string()],
            &[
                "llvmPackages.mlir".to_string(),
                "pkgs.llvmPackages.libllvm".to_string(),
            ],
        );
        assert!(rendered.contains("managedPackages = [\n            pkgs.clang\n          ];"));
        assert!(rendered.contains("userPackages = [\n            pkgs.llvmPackages.mlir\n            pkgs.llvmPackages.libllvm\n          ];"));
        assert!(!rendered.contains("with pkgs;"));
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

        let rendered = render_flake(
            "my-app",
            "nixpkgs",
            &["rustup".to_string()],
            &["ripgrep".to_string()],
        );
        assert!(rendered.contains("nixpkgs.url = \"nixpkgs\";"));
        assert!(rendered.contains("forAllSystems = nixpkgs.lib.genAttrs supportedSystems;"));
        assert!(rendered.contains("ripgrep"));
    }

    #[test]
    fn ensure_direnv_gitignored_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(".gitignore"), "target/").unwrap();

        assert!(ensure_direnv_gitignored(tmp.path()).unwrap());
        assert_eq!(
            fs::read_to_string(tmp.path().join(".gitignore")).unwrap(),
            "target/\n.direnv/\n"
        );
        assert!(!ensure_direnv_gitignored(tmp.path()).unwrap());
    }
}
