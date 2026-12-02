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
    assert!(stdout.contains("--yes"));
    assert!(stdout.contains("--dry-run"));
    assert!(stdout.contains("--force"));
    assert!(stdout.contains("--pkg"));
    assert!(stdout.contains("--no-envrc"));
    assert!(stdout.contains("--no-lock"));
    assert!(stdout.contains("--no-git"));
}

#[test]
fn flint_scan_reports_languages_manifests_and_dev_tools() {
    let tmp = TempDir::new().unwrap();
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
        .arg("scan")
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Python"));
    assert!(stdout.contains("toolchain: poetry"));
    assert!(stdout.contains("ruff"));
    assert!(stdout.contains("JavaScript / TypeScript"));
    assert!(stdout.contains("toolchain: pnpm"));
    assert!(stdout.contains("frontend/package.json"));
    assert!(stdout.contains("just (task runner)"));
    assert!(!stdout.contains("Rust"));
}

#[test]
fn flint_default_command_dry_run_supports_yes_and_pkg() {
    let tmp = TempDir::new().unwrap();
    let cfg_home = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("Cargo.toml"),
        "[package]\nname = \"demo\"\n",
    )
    .unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("src/main.rs"), "fn main() {}\n").unwrap();

    let output = Command::new(bin())
        .arg(tmp.path())
        .args(["--yes", "--dry-run", "--pkg", "ripgrep"])
        .env("XDG_CONFIG_HOME", cfg_home.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("nixpkgs.url = \"nixpkgs\";"));
    assert!(stdout.contains("rustc"));
    assert!(stdout.contains("cargo"));
    assert!(stdout.contains("ripgrep"));
    assert!(!tmp.path().join("flake.nix").exists());
}

#[test]
fn flint_init_yes_writes_flake_envrc_gitignore_and_preserves_user_packages() {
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
        .arg("init")
        .arg(tmp.path())
        .args(["--yes", "--no-lock", "--pkg", "ripgrep"])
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
    assert!(flake.contains("ripgrep"));
    assert_eq!(
        fs::read_to_string(tmp.path().join(".envrc")).unwrap(),
        "use flake\n"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join(".gitignore")).unwrap(),
        ".direnv/\n"
    );

    let git_status = Command::new("git")
        .args(["status", "--short"])
        .current_dir(tmp.path())
        .output()
        .unwrap();
    let status_out = String::from_utf8_lossy(&git_status.stdout);
    assert!(status_out.contains("A  flake.nix"));

    // Re-run with an additional --pkg and ensure ripgrep and .gitignore stay clean
    let second = Command::new(bin())
        .arg("init")
        .arg(tmp.path())
        .args(["--yes", "--no-lock", "--pkg", "fd"])
        .env("XDG_CONFIG_HOME", cfg_home.path())
        .output()
        .unwrap();
    assert!(second.status.success());

    let flake2 = fs::read_to_string(tmp.path().join("flake.nix")).unwrap();
    assert!(flake2.contains("ripgrep"));
    assert!(flake2.contains("fd"));
    assert_eq!(
        fs::read_to_string(tmp.path().join(".gitignore")).unwrap(),
        ".direnv/\n"
    );
}
