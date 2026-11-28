# flint

**Flake Initializer**: a CLI tool that scans your project, detects the languages it uses, and generates a minimal Nix `flake.nix` dev environment for it.

Instead of writing a flake by hand, run `flint init`, confirm what it found, pick your toolchains, and get a working `devShell`.

## Features

- **Language detection** by file extension and manifest files (`Cargo.toml`, `package.json`, `go.mod`, ...).
- **Respects ignore files.** `.gitignore`, `.ignore`, global git ignores and hidden directories are skipped, so `node_modules/` or `target/` won't produce false positives.
- **Smart toolchain suggestions.** Lockfiles and manifests pre-select the likely toolchain (e.g. `pnpm-lock.yaml` suggests pnpm, `uv.lock` suggests uv).
- **Interactive prompts** to choose which languages to include and which toolchain to use for each.
- **Safe re-runs.** flint only rewrites the block between its own markers; anything you add to `userPackages` is preserved.
- **Extras handled for you:** creates `.envrc` (`use flake`), runs `git add flake.nix` so Nix can see it, and generates `flake.lock` via `nix flake lock`.
- **Dry run mode** to preview the output without touching any files.

## Supported languages

| Language | Detected by | Toolchains (default first) |
|---|---|---|
| Python | `.py`, `.pyi` | `uv`, `pip`/venv, `conda` (micromamba) |
| C / C++ | `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh` | LLVM/Clang, GCC. Adds `cmake` + `ninja` for `CMakeLists.txt`, `meson` + `ninja` for `meson.build` |
| Rust | `.rs` | nixpkgs (`rustc`, `cargo`, `rust-analyzer`, `clippy`, `rustfmt`), `rustup` |
| JavaScript / TypeScript | `.js`, `.jsx`, `.ts`, `.tsx`, `.mjs`, `.cjs` | `npm` (Node.js), `pnpm`, `bun`, `yarn` |
| Go | `.go` | `go` + `gopls` |
| Zig | `.zig` | `zig` + `zls` |
| Java | `.java` | Maven, Gradle, JDK 21 only (all on JDK 21) |

Run `flint list` to see the full, current list with the exact nixpkgs packages for each toolchain.

## Requirements

- [Nix](https://nixos.org/download) with flakes enabled (needed to generate `flake.lock`; flint will warn and skip locking if `nix` isn't on your `PATH`)
- `git` (optional, used to track `flake.nix` when the project is a git repo)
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
flint <COMMAND>

Commands:
  init    Scan the current directory and generate or update flake.nix
  config  Interactively configure global defaults in ~/.config/flint/config.toml
  list    List all supported languages and toolchain options
```

### `flint init`

Run it from the root of your project:

```sh
cd my-project
flint init
```

flint will:

1. Scan the directory and list the languages it found.
2. Ask which languages to include (all are selected by default).
3. Ask which toolchain to use for languages with more than one option.
4. Write `flake.nix`, create `.envrc` if missing, `git add flake.nix`, and run `nix flake lock`.

Then enter the environment:

```sh
nix develop
# or, with direnv:
direnv allow
```

| Flag | Description |
|---|---|
| `--dry-run` | Print the generated `flake.nix` to stdout without writing any files |
| `--force` | Overwrite an existing `flake.nix` that has no flint markers, without asking |

### `flint config`

Interactively set global defaults, stored at `$XDG_CONFIG_HOME/flint/config.toml` (falling back to `~/.config/flint/config.toml`). On your first `flint init`, you'll be prompted to set these automatically.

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

Prints every supported language, its file extensions, and the packages each toolchain installs.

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

When you run `flint init` again in a project that already has these markers, only the content between `flint:managed-start` and `flint:managed-end` is replaced. Put your own additions in `userPackages` and they will be left alone.

If an existing `flake.nix` has no markers, flint asks before overwriting it (or use `--force`).

## Example

```console
$ flint init
Detected project languages:
? Select languages to include in flake.nix (Space to toggle, Enter to confirm)
> [x] Python (12 files, manifests: uv.lock, pyproject.toml)
  [x] C / C++ (4 files, manifests: CMakeLists.txt)

Created ./flake.nix (channel: nixpkgs, packages: clang, cmake, lld, lldb, ninja, python3, uv)
.envrc created (with `use flake`)
.git found, started tracking flake.nix
Generated flake.lock
```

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
  main.rs        entry point and `init` flow
  cli.rs         clap command/flag definitions
  scanner.rs     project walking and language/manifest detection
  registry.rs    supported languages, toolchains, and manifest rules
  prompt.rs      interactive selection prompts
  generator.rs   flake rendering, marker merging, .envrc, git and lock handling
  config.rs      global config loading and saving
tests/
  integration_tests.rs
```

### Adding a language

Add a variant to `LanguageId` and a matching `LanguageSpec` entry in `src/registry.rs` with its file extensions, toolchains (as nixpkgs attribute names), and any manifest rules.
