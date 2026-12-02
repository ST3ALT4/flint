# flint

Scan a project, detect its languages and dev tools, and generate a minimal Nix `flake.nix` dev shell.

## Install

```sh
cargo install --path .
```

## Usage

```sh
flint                  # scan current dir and generate/update flake.nix (same as `flint init`)
flint preview          # show detected stack and preview flake.nix without writing files
flint config           # set defaults in ~/.config/flint/config.toml
flint list             # list supported languages, toolchains, and dev tools
```

Common flags for `flint` / `flint init`:
- `[PATH]` — target directory (default `.`)
- `-y, --yes` — accept detected defaults without prompts
- `--pkg <PACKAGE>` — add an extra nixpkgs package to `userPackages` (repeatable)
- `--force` — overwrite an existing `flake.nix` without flint markers
- `--no-envrc` / `--no-lock` — skip `.envrc` or `flake.lock`

## Supported

- **Languages:** Python (`uv`, `poetry`, `pdm`, `pip`, `conda`), C/C++ (`clang`, `gcc`, `cmake`, `meson`), Rust (`nixpkgs`, `rustup`), JS/TS (`npm`, `pnpm`, `bun`, `yarn`, `deno`), Go, Zig, Java (`maven`, `gradle`, `jdk21`).
- **Dev tools:** `just`, `gnumake`, `go-task`, `protobuf`/`buf`, `pre-commit`.

## Re-runs

`flint` only updates packages inside `# flint:managed-start` ... `# flint:managed-end`. Put your own packages in `userPackages` and they are preserved.
