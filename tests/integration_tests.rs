use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_flint")
}

#[test]
fn flint_list_prints_supported_languages() {
    let output = Command::new(bin()).arg("list").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Python"));
    assert!(stdout.contains("C / C++"));
    assert!(stdout.contains("uv"));
    assert!(stdout.contains("llvm"));
}

#[test]
fn flint_init_help_shows_only_allowed_flags() {
    let output = Command::new(bin()).args(["init", "--help"]).output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--dry-run"));
    assert!(stdout.contains("--no-envrc"));
    assert!(stdout.contains("--no-lock"));
    assert!(stdout.contains("--force"));
    assert!(!stdout.contains("--yes"));
    assert!(!stdout.contains("--lang"));
    assert!(!stdout.contains("--channel"));
    assert!(!stdout.contains("--output"));
}
