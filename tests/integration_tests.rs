use std::fs;
use std::process::Command;
use tempfile::TempDir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_flint")
}

#[test]
fn flint_list_prints_supported_languages_and_tools() {
    let output = Command::new(bin()).arg("list").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Python"));
    assert!(stdout.contains("C / C++"));
    assert!(stdout.contains("uv"));
    assert!(stdout.contains("poetry"));
    assert!(stdout.contains("llvm"));
    assert!(stdout.contains("just"));
    assert!(stdout.contains("pre-commit"));
}

#[test]
fn flint_init_help_lists_expected_flags() {
    let output = Command::new(bin())
        .args(["init", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--defaults"));
    assert!(stdout.contains("--force"));
    assert!(stdout.contains("--pkg"));
    assert!(stdout.contains("--no-envrc"));
    assert!(stdout.contains("--no-lock"));
    assert!(stdout.contains("--channel"));
    assert!(!stdout.contains("--dry-run"));
    assert!(!stdout.contains("--no-git"));
}

#[test]
fn flint_preview_shows_detected_summary_and_rendered_flake() {
    let tmp = TempDir::new().unwrap();
    let cfg_home = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("pyproject.toml"),
        "[tool.poetry]\nname = \"app\"\n[tool.ruff]\nline-length = 88\n",
    )
    .unwrap();
    fs::create_dir_all(tmp.path().join("frontend")).unwrap();
    fs::write(
        tmp.path().join("frontend/package.json"),
        r#"{"packageManager":"pnpm@9.0.0"}"#,
    )
    .unwrap();
    fs::write(tmp.path().join("Justfile"), "test:\n\techo ok\n").unwrap();
    fs::create_dir_all(tmp.path().join("node_modules")).unwrap();
    fs::write(tmp.path().join("node_modules/ignored.rs"), "fn main() {}\n").unwrap();

    let output = Command::new(bin())
        .arg("preview")
        .arg(tmp.path())
        .args(["--defaults", "--pkg", "ripgrep"])
        .env("XDG_CONFIG_HOME", cfg_home.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Python"));
    assert!(stdout.contains("toolchain: poetry"));
    assert!(stdout.contains("ruff"));
    assert!(stdout.contains("JavaScript / TypeScript"));
    assert!(stdout.contains("toolchain: pnpm"));
    assert!(stdout.contains("frontend/package.json"));
    assert!(stdout.contains("just (task runner)"));
    assert!(!stdout.contains("Rust"));
    assert!(stdout.contains("nixpkgs.url = \"github:NixOS/nixpkgs/nixos-unstable\";"));
    assert!(stdout.contains("formatter = forAllSystems"));
    assert!(stdout.contains("POETRY_VIRTUALENVS_PREFER_ACTIVE_PYTHON = \"true\";"));
    assert!(stdout.contains("ripgrep"));
    assert!(!tmp.path().join("flake.nix").exists());

    let pinned = Command::new(bin())
        .arg("preview")
        .arg(tmp.path())
        .args(["--defaults", "--channel", "nixos-26.05"])
        .env("XDG_CONFIG_HOME", cfg_home.path())
        .output()
        .unwrap();
    assert!(pinned.status.success());
    let pinned_out = String::from_utf8_lossy(&pinned.stdout);
    assert!(pinned_out.contains("nixpkgs.url = \"github:NixOS/nixpkgs/nixos-26.05\";"));
}

#[test]
fn flint_default_init_yes_writes_flake_envrc_without_git_staging_and_preserves_user_packages() {
    let tmp = TempDir::new().unwrap();
    let cfg_home = TempDir::new().unwrap();

    let git_init = Command::new("git")
        .arg("init")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(git_init.status.success());

    fs::write(tmp.path().join("app.py"), "print('hi')\n").unwrap();
    fs::write(tmp.path().join("uv.lock"), "").unwrap();

    let first = Command::new(bin())
        .arg(tmp.path())
        .args(["--defaults", "--no-lock", "--pkg", "ripgrep"])
        .env("XDG_CONFIG_HOME", cfg_home.path())
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    let flake = fs::read_to_string(tmp.path().join("flake.nix")).unwrap();
    assert!(flake.contains("python3"));
    assert!(flake.contains("uv"));
    assert!(flake.contains("userPackages = [ pkgs.ripgrep ];"));
    assert!(flake.contains("UV_PYTHON_DOWNLOADS = \"never\";"));
    assert_eq!(
        fs::read_to_string(tmp.path().join(".envrc")).unwrap(),
        "use flake\n"
    );
    // Git staging is off by default in --defaults mode
    assert!(!tmp.path().join(".gitignore").exists());

    let git_status = Command::new("git")
        .args(["status", "--short"])
        .current_dir(tmp.path())
        .output()
        .unwrap();
    let status_out = String::from_utf8_lossy(&git_status.stdout);
    assert!(status_out.contains("?? flake.nix"));

    // Re-run with an additional --pkg and ensure ripgrep is preserved
    let second = Command::new(bin())
        .arg("init")
        .arg(tmp.path())
        .args([
            "--defaults",
            "--no-lock",
            "--pkg",
            "fd",
            "--pkg",
            "pkgs.llvmPackages.mlir",
            "--pkg",
            "llvmPackages.libllvm",
        ])
        .env("XDG_CONFIG_HOME", cfg_home.path())
        .output()
        .unwrap();
    assert!(second.status.success());

    let flake2 = fs::read_to_string(tmp.path().join("flake.nix")).unwrap();
    assert!(flake2.contains("pkgs.ripgrep"));
    assert!(flake2.contains("pkgs.fd"));
    assert!(flake2.contains("pkgs.llvmPackages.mlir"));
    assert!(flake2.contains("pkgs.llvmPackages.libllvm"));
    assert!(!flake2.contains("pkgs.pkgs."));
    assert!(!flake2.contains("with pkgs;"));
    assert!(flake2.contains("userPackages = [\n            pkgs.ripgrep\n            pkgs.fd\n"));
}
