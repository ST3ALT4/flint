use crate::registry::{
    find_by_extension, find_tool_by_extension, LanguageId, LanguageSpec, ToolSpec, REGISTRY,
    TOOL_REGISTRY,
};
use anyhow::{Context, Result};
use ignore::WalkBuilder;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_SHEBANG_BYTES: usize = 128;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".direnv",
    ".venv",
    "venv",
    ".virtualenv",
    "node_modules",
    "target",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    "dist",
    "build",
    "out",
    "vendor",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".gradle",
    ".idea",
    ".vscode",
    ".cache",
    "coverage",
    "zig-cache",
    "zig-out",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitInfo {
    pub repo_root: PathBuf,
    pub has_gitignore: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedManifest {
    pub filename: &'static str,
    pub rel_path: String,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct DetectedLanguage {
    pub spec: &'static LanguageSpec,
    pub file_count: usize,
    pub recommended_toolchain: &'static str,
    pub extra_packages: Vec<&'static str>,
    pub matched_manifests: Vec<MatchedManifest>,
}

impl DetectedLanguage {
    pub fn has_root_manifest(&self) -> bool {
        self.matched_manifests.iter().any(|m| m.depth == 0)
    }
}

#[derive(Debug, Clone)]
pub struct DetectedTool {
    pub spec: &'static ToolSpec,
    pub matched_manifests: Vec<MatchedManifest>,
    pub file_count: usize,
}

#[derive(Debug, Clone)]
pub struct ScanResult {
    pub root: PathBuf,
    pub languages: Vec<DetectedLanguage>,
    pub dev_tools: Vec<DetectedTool>,
    pub git: Option<GitInfo>,
    pub scanned_files: usize,
}

#[derive(Debug, Clone)]
struct FoundFile {
    abs_path: PathBuf,
    rel_path: String,
    depth: usize,
}

fn find_git_info(root: &Path) -> Option<GitInfo> {
    let start = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    for dir in start.ancestors() {
        if dir.join(".git").exists() {
            return Some(GitInfo {
                repo_root: dir.to_path_buf(),
                has_gitignore: dir.join(".gitignore").exists(),
            });
        }
    }
    None
}

fn rel_path_and_depth(root: &Path, path: &Path) -> (String, usize) {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let depth = rel.components().count().saturating_sub(1);
    let rel_str = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    (rel_str, depth)
}

fn is_ignored_dir(name: &str) -> bool {
    IGNORED_DIRS.contains(&name)
}

fn detect_shebang(path: &Path) -> Option<(LanguageId, Option<&'static str>)> {
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; MAX_SHEBANG_BYTES];
    let n = file.read(&mut buf).ok()?;
    let slice = &buf[..n];
    if !slice.starts_with(b"#!") {
        return None;
    }

    let first_line = slice.split(|&b| b == b'\n').next().unwrap_or(slice);
    let text = std::str::from_utf8(first_line).ok()?.trim();
    let rest = text.trim_start_matches("#!").trim();
    let mut parts = rest.split_whitespace();
    let first = parts.next()?;
    let bin = Path::new(first)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(first);

    let target = if bin == "env" {
        let mut next = parts.next()?;
        while next.starts_with('-') {
            next = parts.next()?;
        }
        Path::new(next)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(next)
    } else {
        bin
    };

    if target.starts_with("python") {
        Some((LanguageId::Python, None))
    } else if target == "node" || target == "nodejs" {
        Some((LanguageId::JavaScript, None))
    } else if target == "bun" {
        Some((LanguageId::JavaScript, Some("bun")))
    } else if target == "deno" {
        Some((LanguageId::JavaScript, Some("deno")))
    } else {
        None
    }
}

fn read_bounded(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut content = String::new();
    file.take(MAX_MANIFEST_BYTES)
        .read_to_string(&mut content)
        .ok()?;
    Some(content)
}

fn push_unique_pkg(packages: &mut Vec<&'static str>, pkg: &'static str) {
    if !packages.contains(&pkg) {
        packages.push(pkg);
    }
}

fn inspect_pyproject(path: &Path) -> (Option<&'static str>, Vec<&'static str>) {
    let Some(raw) = read_bounded(path) else {
        return (None, Vec::new());
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        return (None, Vec::new());
    };

    let mut toolchain = None;
    let mut extras = Vec::new();
    if let Some(tool) = doc.get("tool").and_then(|v| v.as_table()) {
        if tool.contains_key("poetry") {
            toolchain = Some("poetry");
        } else if tool.contains_key("pdm") {
            toolchain = Some("pdm");
        } else if tool.contains_key("uv") {
            toolchain = Some("uv");
        }

        if tool.contains_key("ruff") {
            push_unique_pkg(&mut extras, "ruff");
        }
        if tool.contains_key("mypy") {
            push_unique_pkg(&mut extras, "mypy");
        }
    }
    (toolchain, extras)
}

fn extract_json_string_field<'a>(raw: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let key_idx = raw.find(&needle)?;
    let after_key = &raw[key_idx + needle.len()..];
    let colon_idx = after_key.find(':')?;
    let after_colon = after_key[colon_idx + 1..].trim_start();
    let rest = after_colon.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn inspect_package_json(path: &Path) -> (Option<&'static str>, Vec<&'static str>) {
    let Some(raw) = read_bounded(path) else {
        return (None, Vec::new());
    };

    let mut toolchain = None;
    if let Some(pm) = extract_json_string_field(&raw, "packageManager") {
        if pm.starts_with("pnpm@") || pm == "pnpm" {
            toolchain = Some("pnpm");
        } else if pm.starts_with("yarn@") || pm == "yarn" {
            toolchain = Some("yarn");
        } else if pm.starts_with("bun@") || pm == "bun" {
            toolchain = Some("bun");
        } else if pm.starts_with("npm@") || pm == "npm" {
            toolchain = Some("npm");
        } else if pm.starts_with("deno@") || pm == "deno" {
            toolchain = Some("deno");
        }
    }

    let mut extras = Vec::new();
    if raw.contains("\"typescript\"") {
        push_unique_pkg(&mut extras, "typescript");
    }

    (toolchain, extras)
}

fn collect_toml_dep_names<'a>(
    table: &'a toml::map::Map<String, toml::Value>,
    out: &mut Vec<&'a str>,
) {
    for section in ["dependencies", "build-dependencies", "dev-dependencies"] {
        if let Some(deps) = table.get(section).and_then(|v| v.as_table()) {
            for name in deps.keys() {
                out.push(name.as_str());
            }
        }
    }
    if let Some(targets) = table.get("target").and_then(|v| v.as_table()) {
        for cfg in targets.values() {
            if let Some(cfg_table) = cfg.as_table() {
                for section in ["dependencies", "build-dependencies"] {
                    if let Some(deps) = cfg_table.get(section).and_then(|v| v.as_table()) {
                        for name in deps.keys() {
                            out.push(name.as_str());
                        }
                    }
                }
            }
        }
    }
}

fn inspect_cargo_toml(path: &Path) -> Vec<&'static str> {
    let Some(raw) = read_bounded(path) else {
        return Vec::new();
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        return Vec::new();
    };

    let mut extras = Vec::new();
    let Some(table) = doc.as_table() else {
        return extras;
    };

    let mut dep_names = Vec::new();
    collect_toml_dep_names(table, &mut dep_names);

    for dep in dep_names {
        match dep {
            "openssl-sys" => {
                push_unique_pkg(&mut extras, "pkg-config");
                push_unique_pkg(&mut extras, "openssl");
            }
            "pkg-config" => {
                push_unique_pkg(&mut extras, "pkg-config");
            }
            "bindgen" => {
                push_unique_pkg(&mut extras, "clang");
            }
            "cmake" => {
                push_unique_pkg(&mut extras, "cmake");
            }
            _ => {}
        }
    }
    extras
}

/// Scans `root` while respecting `.gitignore`, `.ignore`, and skipping vendor/build directories.
/// Returns detected languages (prioritizing root manifests), dev tools, and git metadata.
pub fn scan_project(root: &Path) -> Result<ScanResult> {
    let mut lang_counts: BTreeMap<LanguageId, usize> = BTreeMap::new();
    let mut shebang_hints: HashMap<LanguageId, &'static str> = HashMap::new();
    let mut tool_counts: HashMap<&'static str, usize> = HashMap::new();
    let mut manifests_by_name: HashMap<String, Vec<FoundFile>> = HashMap::new();
    let mut scanned_files = 0usize;

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_some_and(|ft| ft.is_dir()) {
                if let Some(name) = entry.file_name().to_str() {
                    return !is_ignored_dir(name);
                }
            }
            true
        })
        .build();

    for entry in walker {
        let entry = entry.with_context(|| format!("Error walking {}", root.display()))?;
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        scanned_files += 1;

        let path = entry.path();
        let (rel_path, depth) = rel_path_and_depth(root, path);

        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            manifests_by_name
                .entry(name.to_string())
                .or_default()
                .push(FoundFile {
                    abs_path: path.to_path_buf(),
                    rel_path,
                    depth,
                });
        }

        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if let Some(spec) = find_by_extension(ext) {
                *lang_counts.entry(spec.id).or_insert(0) += 1;
            }
            if let Some(tool) = find_tool_by_extension(ext) {
                *tool_counts.entry(tool.id).or_insert(0) += 1;
            }
        } else if let Some((lang_id, tc_hint)) = detect_shebang(path) {
            *lang_counts.entry(lang_id).or_insert(0) += 1;
            if let Some(tc) = tc_hint {
                shebang_hints.entry(lang_id).or_insert(tc);
            }
        }
    }

    for files in manifests_by_name.values_mut() {
        files.sort_by(|a, b| {
            a.depth
                .cmp(&b.depth)
                .then_with(|| a.rel_path.cmp(&b.rel_path))
        });
    }

    let mut languages = Vec::new();
    for spec in REGISTRY {
        let file_count = lang_counts.get(&spec.id).copied().unwrap_or(0);
        let mut matched_manifests = Vec::new();
        let mut best_toolchain: Option<(usize, &'static str)> = None;
        let mut extra_packages: Vec<&'static str> = Vec::new();

        for rule in spec.manifests {
            let Some(found_list) = manifests_by_name.get(rule.filename) else {
                continue;
            };
            let Some(shallowest) = found_list.first() else {
                continue;
            };

            for found in found_list {
                matched_manifests.push(MatchedManifest {
                    filename: rule.filename,
                    rel_path: found.rel_path.clone(),
                    depth: found.depth,
                });
            }

            let mut rule_toolchain = rule.suggested_toolchain;
            for found in found_list {
                match rule.filename {
                    "pyproject.toml" => {
                        let (tc, extras) = inspect_pyproject(&found.abs_path);
                        if found.depth == shallowest.depth {
                            if let Some(detected_tc) = tc {
                                rule_toolchain = Some(detected_tc);
                            }
                        }
                        for pkg in extras {
                            push_unique_pkg(&mut extra_packages, pkg);
                        }
                    }
                    "package.json" => {
                        let (tc, extras) = inspect_package_json(&found.abs_path);
                        if found.depth == shallowest.depth {
                            if let Some(detected_tc) = tc {
                                rule_toolchain = Some(detected_tc);
                            }
                        }
                        for pkg in extras {
                            push_unique_pkg(&mut extra_packages, pkg);
                        }
                    }
                    "Cargo.toml" => {
                        for pkg in inspect_cargo_toml(&found.abs_path) {
                            push_unique_pkg(&mut extra_packages, pkg);
                        }
                    }
                    _ => {}
                }
            }

            if let Some(tc) = rule_toolchain {
                let should_replace = match best_toolchain {
                    None => true,
                    Some((best_depth, _)) => shallowest.depth < best_depth,
                };
                if should_replace {
                    best_toolchain = Some((shallowest.depth, tc));
                }
            }

            for &pkg in rule.extra_packages {
                push_unique_pkg(&mut extra_packages, pkg);
            }
        }

        matched_manifests.sort_by(|a, b| {
            a.depth
                .cmp(&b.depth)
                .then_with(|| a.rel_path.cmp(&b.rel_path))
        });

        if file_count > 0 || !matched_manifests.is_empty() {
            let recommended_toolchain = best_toolchain
                .map(|(_, tc)| tc)
                .or_else(|| shebang_hints.get(&spec.id).copied())
                .unwrap_or(spec.default_toolchain);

            languages.push(DetectedLanguage {
                spec,
                file_count,
                recommended_toolchain,
                extra_packages,
                matched_manifests,
            });
        }
    }

    languages.sort_by(|a, b| {
        b.has_root_manifest()
            .cmp(&a.has_root_manifest())
            .then_with(|| (!b.matched_manifests.is_empty()).cmp(&!a.matched_manifests.is_empty()))
            .then_with(|| b.file_count.cmp(&a.file_count))
            .then_with(|| a.spec.id.cmp(&b.spec.id))
    });

    let mut dev_tools = Vec::new();
    for tool in TOOL_REGISTRY {
        let mut matched_manifests = Vec::new();
        for &manifest in tool.manifests {
            if let Some(found_list) = manifests_by_name.get(manifest) {
                for found in found_list {
                    matched_manifests.push(MatchedManifest {
                        filename: manifest,
                        rel_path: found.rel_path.clone(),
                        depth: found.depth,
                    });
                }
            }
        }
        matched_manifests.sort_by(|a, b| {
            a.depth
                .cmp(&b.depth)
                .then_with(|| a.rel_path.cmp(&b.rel_path))
        });
        let file_count = tool_counts.get(tool.id).copied().unwrap_or(0);
        if file_count > 0 || !matched_manifests.is_empty() {
            dev_tools.push(DetectedTool {
                spec: tool,
                matched_manifests,
                file_count,
            });
        }
    }

    Ok(ScanResult {
        root: root.to_path_buf(),
        languages,
        dev_tools,
        git: find_git_info(root),
        scanned_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(dir: &Path, rel: &str, content: &str) {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn detects_python_uv_and_cpp_cmake_while_respecting_gitignore() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), ".gitignore", "custom_ignored/\n");
        write(tmp.path(), "app.py", "print('hi')\n");
        write(tmp.path(), "uv.lock", "");
        write(tmp.path(), "src/main.cpp", "int main() {}\n");
        write(tmp.path(), "CMakeLists.txt", "");
        // Unignored vendor/build dirs should still be skipped automatically
        write(tmp.path(), "node_modules/a/index.js", "");
        write(tmp.path(), "target/build.rs", "");
        write(tmp.path(), ".venv/lib/site.py", "");
        write(tmp.path(), "custom_ignored/ignored.go", "package main\n");

        let scan = scan_project(tmp.path()).unwrap();
        let ids: Vec<LanguageId> = scan.languages.iter().map(|d| d.spec.id).collect();
        assert!(ids.contains(&LanguageId::Python));
        assert!(ids.contains(&LanguageId::Cpp));
        assert!(!ids.contains(&LanguageId::JavaScript));
        assert!(!ids.contains(&LanguageId::Rust));
        assert!(!ids.contains(&LanguageId::Go));

        let py = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::Python)
            .unwrap();
        assert_eq!(py.recommended_toolchain, "uv");
        assert_eq!(py.file_count, 1);

        let cpp = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::Cpp)
            .unwrap();
        assert_eq!(cpp.extra_packages, vec!["cmake", "ninja", "pkg-config"]);
    }

    #[test]
    fn inspects_manifest_contents_and_dotfiles() {
        let tmp = TempDir::new().unwrap();
        write(
            tmp.path(),
            "pyproject.toml",
            "[tool.poetry]\nname = \"app\"\n[tool.ruff]\nline-length = 100\n",
        );
        write(
            tmp.path(),
            "frontend/package.json",
            r#"{"name":"web","packageManager":"pnpm@9.0.0","devDependencies":{"typescript":"^5.0.0"}}"#,
        );
        write(
            tmp.path(),
            "Cargo.toml",
            "[package]\nname=\"api\"\n[dependencies]\nopenssl-sys = \"0.9\"\n",
        );
        write(
            tmp.path(),
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"nightly\"\n",
        );
        write(tmp.path(), ".golangci.yml", "linters:\n  enable: []\n");
        write(tmp.path(), "go.mod", "module example.com/app\n");
        write(tmp.path(), "Justfile", "default:\n\techo hi\n");
        write(tmp.path(), ".pre-commit-config.yaml", "repos: []\n");

        let scan = scan_project(tmp.path()).unwrap();

        let py = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::Python)
            .unwrap();
        assert_eq!(py.recommended_toolchain, "poetry");
        assert!(py.extra_packages.contains(&"ruff"));

        let js = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::JavaScript)
            .unwrap();
        assert_eq!(js.recommended_toolchain, "pnpm");
        assert!(js.extra_packages.contains(&"typescript"));
        assert_eq!(js.matched_manifests[0].rel_path, "frontend/package.json");

        let rust = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::Rust)
            .unwrap();
        assert_eq!(rust.recommended_toolchain, "rustup");
        assert!(rust.extra_packages.contains(&"pkg-config"));
        assert!(rust.extra_packages.contains(&"openssl"));

        let go = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::Go)
            .unwrap();
        assert!(go.extra_packages.contains(&"golangci-lint"));

        let tool_ids: Vec<&str> = scan.dev_tools.iter().map(|t| t.spec.id).collect();
        assert!(tool_ids.contains(&"just"));
        assert!(tool_ids.contains(&"pre-commit"));
    }

    #[test]
    fn detects_shebangs_and_prioritizes_root_manifests() {
        let tmp = TempDir::new().unwrap();
        write(
            tmp.path(),
            "scripts/run",
            "#!/usr/bin/env python3\nprint('ok')\n",
        );
        write(
            tmp.path(),
            "scripts/cli",
            "#!/usr/bin/env bun\nconsole.log('ok')\n",
        );
        write(tmp.path(), "Cargo.toml", "[package]\nname = \"root\"\n");
        write(tmp.path(), "examples/a.js", "");
        write(tmp.path(), "examples/b.js", "");
        write(tmp.path(), "examples/c.js", "");

        let scan = scan_project(tmp.path()).unwrap();
        // Root manifest (Cargo.toml) should rank Rust above JS/Python without root manifests
        assert_eq!(scan.languages[0].spec.id, LanguageId::Rust);

        let py = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::Python)
            .unwrap();
        assert_eq!(py.file_count, 1);

        let js = scan
            .languages
            .iter()
            .find(|d| d.spec.id == LanguageId::JavaScript)
            .unwrap();
        assert_eq!(js.recommended_toolchain, "bun");
    }

    #[test]
    fn detects_git_root_from_subdirectory() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        write(tmp.path(), ".gitignore", "target/\n");
        write(tmp.path(), "subpkg/main.rs", "fn main() {}\n");

        let scan = scan_project(&tmp.path().join("subpkg")).unwrap();
        let git = scan.git.expect("should find ancestor git repo");
        assert_eq!(git.repo_root, fs::canonicalize(tmp.path()).unwrap());
        assert!(git.has_gitignore);
    }
}
