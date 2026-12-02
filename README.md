# flint

**Flake Initializer**: a CLI tool that scans your project, detects the languages and dev tools it uses, and generates a minimal Nix `flake.nix` dev environment for it.

Instead of writing a flake by hand, run `flint` (or `flint init`), confirm what it found, pick your toolchains, and get a working `devShell`.

## Features

- **Smart project scanning.** Detects languages by file extension, manifest files (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, ...), and script shebangs (`#!/usr/bin/env python3`, `node`, `bun`, `deno`).
- **Manifest content inspection.** Reads `pyproject.toml` (`[tool.poetry]`, `[tool.pdm]`, `[tool.uv]`, `[tool.ruff]`, `[tool.mypy]`), `package.json` (`packageManager`, `typescript`), `Cargo.toml` (`openssl-sys`, `bindgen`, `cmake`, `pkg-config`), and `rust-toolchain.toml` to infer toolchains and system dependencies automatically.
- **Ignore-aware & monorepo-friendly.** Respects `.gitignore`, `.ignore`, and global git ignores, skips common unignored build/vendor directories (`node_modules`, `target`, `.venv`, `dist`, ...), checks useful dotfiles (`.python-version`, `.golangci.yml`, `.pre-commit-config.yaml`), and prioritizes root manifests over nested subprojects.
- **Dev tool detection.** Auto-detects project utilities (`just`, `gnumake`, `go-task`, `protobuf`/`buf`, `pre-commit`) so you can toggle them right in the prompt.
- **Interactive or zero-prompt (`--yes`).** Confirm selections and add extra `userPackages` interactively, or pass `--yes` and `--pkg` for hands-free setup.
- **Safe re-runs.** flint only rewrites the block between its own markers; anything in `userPackages` is preserved.
- **Extras handled for you:** creates `.envrc` (`use flake`), adds `.direnv/` to `.gitignore`, runs `git add flake.nix` in git repos, and generates `flake.lock` via `nix flake lock`.
- **Inspect or preview safely:** `flint scan` shows what was detected without touching files, and `--dry-run` previews `flake.nix`.

## Supported languages

| Language | Detected by | Toolchains (default first) |
|---|---|---|
| Python | `.py`, `.pyi`, shebangs | `uv`, `poetry`, `pdm`, `pip`/venv, `conda` (micromamba); adds `ruff`/`mypy` from `pyproject.toml` |
| C / C++ | `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh` | LLVM/Clang, GCC; adds `cmake`/`meson` + `ninja` + `pkg-config` for `CMakeLists.txt` / `meson.build` |
| Rust | `.rs` | nixpkgs (`rustc`, `cargo`, `rust-analyzer`, `clippy`, `rustfmt`), `rustup` (auto-suggested with `rust-toolchain.toml`); detects native deps (`pkg-config`, `openssl`, `clang`, `cmake`) |
| JavaScript / TypeScript | `.js`, `.jsx`, `.ts`, `.tsx`, `.mjs`, `.cjs`, shebangs | `npm` (Node.js), `pnpm`, `bun`, `yarn`, `deno`; inspects `packageManager` and adds `typescript` when detected |
| Go | `.go` | `go` + `gopls`; adds `golangci-lint` for `.golangci.yml` / `.golangci.yaml` |
| Zig | `.zig` | `zig` + `zls` |
| Java | `.java` | Maven, Gradle, JDK 21 only (all on JDK 21) |

Auto-detected dev tools: `just` (`Justfile`), `gnumake` (`Makefile`), `go-task` (`Taskfile.yml`), `protobuf` + `buf` (`buf.yaml`, `*.proto`), and `pre-commit` (`.pre-commit-config.yaml`).

Run `flint list` to see the full, current list with the exact nixpkgs packages for each toolchain and dev tool.

## Requirements

- [Nix](https://nixos.org/download) with flakes enabled (needed to generate `flake.lock`; flint will warn and skip locking if `nix` isn't on your `PATH`)
- `git` (optional, used to track `flake.nix` and update `.gitignore` when the project is in a git repo)
- [direnv](https://direnv.net/) (optional, to load the environment automatically via `.envrc`)
- A Rust toolchain to build flint from source

## Installation

Clone and install with Cargo:

```sh
git clone git@github.com:ST3ALT4/flint.git
cd flint
cargo install --path .
```

Or build without installing:

```sh
cargo build --release
./target/release/flint --help
```

## Usage

```
flint [OPTIONS] [PATH] [COMMAND]

Commands:
  init    Scan the project directory and generate or update flake.nix (default)
  scan    Inspect detected languages, manifests, dev tools, and git status without writing files
  config  Interactively configure global defaults in ~/.config/flint/config.toml
  list    List all supported languages, toolchains, and dev tools
```

### `flint` / `flint init`

Run it from the root of your project (or pass a path):

```sh
cd my-project
flint        # equivalent to `flint init`
```

flint will:

1. Scan the directory for languages, manifest details, and dev tools.
2. Ask which languages, toolchains, dev tools, and optional extra packages to include (or accept all defaults immediately with `--yes`).
3. Write `flake.nix`, create `.envrc` if missing, add `.direnv/` to `.gitignore` and stage `flake.nix` in git repos, and run `nix flake lock`.

Then enter the environment:

```sh
nix develop
# or, with direnv:
direnv allow
```

| Flag | Description |
|---|---|
| `[PATH]` | Target project directory (defaults to `.`) |
| `-y`, `--yes` | Accept all detected defaults without interactive prompts |
| `--pkg <PACKAGE>` | Add an extra nixpkgs package to `userPackages` (repeatable) |
| `--dry-run` | Print the generated `flake.nix` to stdout without writing any files |
| `--force` | Overwrite an existing `flake.nix` that has no flint markers, without asking |
| `--no-envrc` | Skip creating `.envrc` for this run |
| `--no-lock` | Skip running `nix flake lock` for this run |
| `--no-git` | Skip git staging and `.gitignore` updates for this run |

### `flint scan`

Inspect what flint detects in a directory without modifying any files:

```sh
flint scan [PATH]
```

### `flint config`

Interactively set global defaults, stored at `$XDG_CONFIG_HOME/flint/config.toml` (falling back to `~/.config/flint/config.toml`). On your first interactive `flint` / `flint init`, you'll be prompted to set these automatically.

```toml
nixpkgs_channel = "nixpkgs"
create_envrc = true
generate_lock = true
```

`nixpkgs_channel` controls the `nixpkgs` input used in generated flakes:

| Value | Resulting input |
|---|---|
| `nixpkgs` (default) | `nixpkgs` (your system's registry entry) |
| `nixos-unstable`, `nixos-25.05`, `nixos-24.11`, or any other branch name | `github:NixOS/nixpkgs/<branch>` |
| Anything containing `:` or `/` | Used verbatim as a flake URL |

### `flint list`

Prints every supported language, its file extensions, the packages each toolchain installs, and auto-detected dev tools.

## How re-runs work

The generated `flake.nix` contains a managed block and a block that is yours:

```nix
# flint:managed-start
managedPackages = with pkgs; [
  rustup
];
# flint:managed-end

# Add your own packages here; flint will preserve this list on re-runs.
userPackages = with pkgs; [
];
```

When you run `flint` / `flint init` again in a project that already has these markers, only the content between `flint:managed-start` and `flint:managed-end` is replaced (any new `--pkg` or prompted extra packages are appended to `userPackages` without duplicates). Put your own additions in `userPackages` and they will be left alone.

If an existing `flake.nix` has no markers, flint asks before overwriting it (or use `--force`).

## Development

The repo ships its own flake with a dev shell (generated by flint itself):

```sh
nix develop      # or `direnv allow`
cargo build
cargo test
```

Project layout:

```
src/
  main.rs        entry point, `scan` and `init` flow
  cli.rs         clap command/flag definitions
  scanner.rs     project walking, manifest/shebang inspection, and git detection
  registry.rs    supported languages, toolchains, manifest rules, and dev tools
  prompt.rs      interactive selection prompts and `--yes` auto-selection
  generator.rs   flake rendering, marker/userPackages merging, .envrc, git and lock handling
  config.rs      global config loading and saving
tests/
  integration_tests.rs
```
