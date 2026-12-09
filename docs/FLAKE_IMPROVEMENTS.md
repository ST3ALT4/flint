# Comparing `flint` Generated Flakes vs. `wisp/flake.nix` — Future Improvements

This document compares the `flake.nix` template rendered by `flint` ([`src/generator.rs`](../src/generator.rs)) with the production flake in [`wisp/flake.nix`](../../wisp/flake.nix) to highlight what `flint` already gets right and concrete improvements to add in future releases.

> **Status (2026-12-10):** Items 1, 2, 3 and 6 are implemented, item 4 is partly done, and item 5 is deferred. See [Implementation Status](#4-implementation-status).

---

## 1. Side-by-Side Comparison

| Aspect | `flint` Rendered `flake.nix` | `wisp/flake.nix` |
| :--- | :--- | :--- |
| **System fan-out** | `nixpkgs.lib.genAttrs supportedSystems` (4 standard systems, zero `flake-utils` dep) | Same — pure `nixpkgs.lib.genAttrs supportedSystems` |
| **`nixpkgs` input** | Defaults to `"nixpkgs"` (system registry) or older presets (`nixos-24.11`, `nixos-25.05`) | `"github:NixOS/nixpkgs/nixos-unstable"` (reproducible branch ref, works cleanly across CI & remote machines) |
| **`devShells.default`** | `pkgs.mkShell { packages = managedPackages ++ userPackages; }` | `pkgs.mkShell` with `packages` + `env = { RUST_SRC_PATH = ...; }` |
| **Package reference style** | Explicit `pkgs.<name>` (no `with pkgs;`) | Explicit `pkgs.<name>` (no `with pkgs;`) |
| **`formatter` output** | Not emitted | `formatter = forAllSystems (s: nixpkgs.legacyPackages.${s}.nixfmt);` (`nix fmt`) |
| **`packages` output** | Not emitted (`devShells` only) | `packages.wisp` & `default` (`rustPlatform.buildRustPackage` + `cargoLock.lockFile = ./Cargo.lock` + `makeWrapper`) |
| **`checks` output** | Not emitted | `checks.wisp-build-and-test` & `checks.wisp-fmt` (`nixfmt --check`) |
| **`nixosModules` output** | Not emitted | `nixosModules.wisp-llama` & `default` (`systemd` service + firewall option) |
| **Rust stdlib / MSRV** | Offers `nixpkgs` (`rustc`, `cargo`, `rust-analyzer`, `clippy`, `rustfmt`) or `rustup`, without `RUST_SRC_PATH` | Exports `RUST_SRC_PATH` for `rust-analyzer` and supports `luajit` / `llama-cpp` dev & runtime deps |

---

## 2. What `flint` Already Gets Right

1. **Zero `flake-utils` bloat:** `src/generator.rs` already uses `nixpkgs.lib.genAttrs supportedSystems` instead of pulling in `numtide/flake-utils` (unlike `flint`'s own older `flake.nix`, which can itself be regenerated!).
2. **Avoids `with pkgs;`:** `format_pkg_ref` prefixes `pkgs.*` explicitly, avoiding shadowing bugs and matching modern Nix linting (`statix` / `deadnix`).
3. **Non-destructive regeneration:** `# flint:managed-start` / `# flint:managed-end` + `userPackages` preserves hand-edited additions across re-runs.

---

## 3. Concrete Improvements for `flint`

### 1. Update Channel Presets & Default Input (`src/config.rs`)
- `CHANNEL_PRESETS` currently stops at `nixos-25.05` and `nixos-24.11`, and `DEFAULT_CHANNEL` is `"nixpkgs"` (the local flake registry).
- **Improvement:** Update presets to include current releases (`nixos-25.11`, `nixos-26.05`, `nixos-unstable`) and consider defaulting to `github:NixOS/nixpkgs/nixos-unstable` (or letting `"nixpkgs"` remain opt-in) so generated `flake.lock` files behave identically on fresh remote hosts and CI runners.

### 2. Emit `formatter` for `nix fmt` (`src/generator.rs`)
- Modern flakes expose `formatter` so `nix fmt` and `nix flake check` work out of the box.
- **Improvement:** Add:
  ```nix
  formatter = forAllSystems (system: nixpkgs.legacyPackages.${system}.nixfmt);
  ```

### 3. Export `env` (`RUST_SRC_PATH`) in Rust `devShells` (`src/generator.rs` / `src/registry.rs`)
- Without `RUST_SRC_PATH`, `rust-analyzer` inside pure `nixpkgs` Rust shells cannot locate stdlib source (`core`/`alloc`/`std`) unless `rustup` is used.
- **Improvement:** Allow language specs in `registry.rs` to contribute `env` entries rendered inside `pkgs.mkShell { env = { ... }; }` (using modern Nix `env = { ... }` rather than legacy top-level shell attr injection):
  ```nix
  env = {
    RUST_SRC_PATH = "${pkgs.rust.packages.stable.rustPlatform.rustLibSrc}";
  };
  ```

### 4. Inspect `Cargo.toml` MSRV / Edition & `rustup` Caveat (`src/scanner.rs`)
- Projects like `wisp` specify `edition = "2024"` and `rust-version = "1.89"` without a `rust-toolchain.toml`, and `rustup` on NixOS fails to run downloaded dynamic ELF binaries unless `programs.nix-ld.enable = true`.
- **Improvement:**
  - Read `package.rust-version` / `workspace.package.rust-version` in `inspect_cargo_toml` and warn if `rustup` is selected on NixOS (or offer a `fenix` / `rust-overlay` option when `rust-toolchain.toml` is present).
  - Detect `[workspace]` in `Cargo.toml` and also inspect workspace member `Cargo.toml` manifests for native deps (`pkg-config`, `openssl`, `cmake`, `clang`).

### 5. Optional `--with-package` / `--with-checks` Flag (`src/cli.rs` + `src/generator.rs`)
- `flint` focuses on `devShells.default`, which is great for quick onboarding, but projects shipping CLI binaries or daemons (like `wisp`) also need `packages.default` and `checks`.
- **Improvement:** Add an opt-in `--with-package` (or template preset) generating a starter `rustPlatform.buildRustPackage` (when `Cargo.toml` + `Cargo.lock` exist) and `checks` (`nixfmt --check` / build check) while keeping `devShells.default` clean via `inputsFrom` or shared package lists.

### 6. Align `flint`'s Own `flake.nix` with `flint`'s Latest Generator
- `flint/flake.nix` itself still uses `flake-utils`, `with pkgs;`, and `rustup` instead of `flint`'s newer `nixpkgs.lib.genAttrs` + `rustc`/`cargo` template (`flint --force` or migrating it to also expose `packages.default = rustPlatform.buildRustPackage ...`).

---

## 4. Implementation Status

| # | Improvement | Status |
| :--- | :--- | :--- |
| 1 | Channel presets & default input | ✅ The default is `nixos-unstable`. Presets: `nixos-unstable`, `nixos-26.11`, `nixos-26.05`, `nixpkgs` (registry), custom. Added a per-run `--channel` override. |
| 2 | `formatter` for `nix fmt` | ✅ Always emitted. Generated flakes use nixfmt (RFC 166) layout: `[ ]`, inline single items, `{ nixpkgs, ... }`. |
| 3 | devShell `env` | ✅ `ToolchainOption.env` in `registry.rs` produces `managedEnv` inside the managed block, which is passed to `mkShell { env = managedEnv; }`. Covers Rust, Python, C/C++, Go, Java and Deno. Older flakes that don't reference `managedEnv` are left untouched, and flint prints a hint. |
| 4 | Cargo MSRV / workspace / rustup caveat | ◐ Workspace member `Cargo.toml`s were already inspected for native deps. flint now warns when rustup is chosen on NixOS (nix-ld). MSRV parsing and fenix/rust-overlay are not implemented. |
| 5 | `--with-package` / `checks` | ⏸ Deferred. |
| 6 | flint's own `flake.nix` | ✅ Regenerated with `flint --force` (no flake-utils, nixpkgs Rust toolchain, `RUST_SRC_PATH`, formatter). `--force` now regenerates flakes that have markers too, and keeps `userPackages`. |
