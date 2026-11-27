use crate::registry::{find_by_extension, LanguageId, LanguageSpec, REGISTRY};
use anyhow::{Context, Result};
use ignore::WalkBuilder;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct DetectedLanguage {
    pub spec: &'static LanguageSpec,
    pub file_count: usize,
    pub recommended_toolchain: &'static str,
    pub extra_packages: Vec<&'static str>,
    pub matched_manifests: Vec<&'static str>,
}

/// Scans `root` while respecting `.gitignore`, `.ignore`, and hidden directories.
/// Returns detected languages sorted by file count descending (then registry order).
pub fn scan_project(root: &Path) -> Result<Vec<DetectedLanguage>> {
    let mut counts: BTreeMap<LanguageId, usize> = BTreeMap::new();
    let mut seen_manifests: HashSet<String> = HashSet::new();

    let walker = WalkBuilder::new(root)
        .hidden(true)
        .require_git(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .build();

    for entry in walker {
        let entry = entry.with_context(|| format!("Error walking {}", root.display()))?;
        let file_type = match entry.file_type() {
            Some(ft) => ft,
            None => continue,
        };
        if !file_type.is_file() {
            continue;
        }

        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            seen_manifests.insert(name.to_string());
        }

        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if let Some(spec) = find_by_extension(ext) {
                *counts.entry(spec.id).or_insert(0) += 1;
            }
        }
    }

    let mut detected = Vec::new();
    for spec in REGISTRY {
        let file_count = counts.get(&spec.id).copied().unwrap_or(0);
        let mut matched_manifests = Vec::new();
        let mut recommended_toolchain: Option<&'static str> = None;
        let mut extra_packages: Vec<&'static str> = Vec::new();

        for rule in spec.manifests {
            if seen_manifests.contains(rule.filename) {
                matched_manifests.push(rule.filename);
                if recommended_toolchain.is_none() {
                    recommended_toolchain = rule.suggested_toolchain;
                }
                for &pkg in rule.extra_packages {
                    if !extra_packages.contains(&pkg) {
                        extra_packages.push(pkg);
                    }
                }
            }
        }

        if file_count > 0 || !matched_manifests.is_empty() {
            detected.push(DetectedLanguage {
                spec,
                file_count,
                recommended_toolchain: recommended_toolchain.unwrap_or(spec.default_toolchain),
                extra_packages,
                matched_manifests,
            });
        }
    }

    detected.sort_by(|a, b| {
        b.file_count
            .cmp(&a.file_count)
            .then_with(|| a.spec.id.cmp(&b.spec.id))
    });

    Ok(detected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
        write(tmp.path(), ".gitignore", "node_modules/\ntarget/\n");
        write(tmp.path(), "app.py", "print('hi')\n");
        write(tmp.path(), "uv.lock", "");
        write(tmp.path(), "src/main.cpp", "int main() {}\n");
        write(tmp.path(), "CMakeLists.txt", "");
        write(tmp.path(), "node_modules/a/index.js", "");
        write(tmp.path(), "target/build.rs", "");

        let detected = scan_project(tmp.path()).unwrap();
        let ids: Vec<LanguageId> = detected.iter().map(|d| d.spec.id).collect();
        assert!(ids.contains(&LanguageId::Python));
        assert!(ids.contains(&LanguageId::Cpp));
        assert!(!ids.contains(&LanguageId::JavaScript));
        assert!(!ids.contains(&LanguageId::Rust));

        let py = detected.iter().find(|d| d.spec.id == LanguageId::Python).unwrap();
        assert_eq!(py.recommended_toolchain, "uv");

        let cpp = detected.iter().find(|d| d.spec.id == LanguageId::Cpp).unwrap();
        assert_eq!(cpp.extra_packages, vec!["cmake", "ninja"]);
    }
}
