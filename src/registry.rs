#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LanguageId {
    Python,
    Cpp,
    Rust,
    JavaScript,
    Go,
    Zig,
    Java,
}

#[derive(Debug, Clone, Copy)]
pub struct ToolchainOption {
    pub id: &'static str,
    pub label: &'static str,
    pub packages: &'static [&'static str],
    /// devShell environment variables as `(NAME, raw Nix expression)` pairs,
    /// rendered into `managedEnv` and passed to `pkgs.mkShell { env = ...; }`.
    pub env: &'static [(&'static str, &'static str)],
}

#[derive(Debug, Clone, Copy)]
pub struct ManifestRule {
    pub filename: &'static str,
    pub suggested_toolchain: Option<&'static str>,
    pub extra_packages: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct LanguageSpec {
    pub id: LanguageId,
    pub display_name: &'static str,
    pub extensions: &'static [&'static str],
    pub default_toolchain: &'static str,
    pub toolchains: &'static [ToolchainOption],
    pub manifests: &'static [ManifestRule],
}

#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub manifests: &'static [&'static str],
    pub extensions: &'static [&'static str],
    pub packages: &'static [&'static str],
}

pub static TOOL_REGISTRY: &[ToolSpec] = &[
    ToolSpec {
        id: "just",
        display_name: "just (task runner)",
        manifests: &["Justfile", "justfile"],
        extensions: &[],
        packages: &["just"],
    },
    ToolSpec {
        id: "make",
        display_name: "GNU Make",
        manifests: &["Makefile", "GNUmakefile"],
        extensions: &[],
        packages: &["gnumake"],
    },
    ToolSpec {
        id: "task",
        display_name: "Task (go-task)",
        manifests: &["Taskfile.yml", "Taskfile.yaml"],
        extensions: &[],
        packages: &["go-task"],
    },
    ToolSpec {
        id: "protobuf",
        display_name: "Protobuf / Buf",
        manifests: &["buf.yaml", "buf.gen.yaml"],
        extensions: &["proto"],
        packages: &["protobuf", "buf"],
    },
    ToolSpec {
        id: "pre-commit",
        display_name: "pre-commit",
        manifests: &[".pre-commit-config.yaml"],
        extensions: &[],
        packages: &["pre-commit"],
    },
];

pub static REGISTRY: &[LanguageSpec] = &[
    LanguageSpec {
        id: LanguageId::Python,
        display_name: "Python",
        extensions: &["py", "pyi"],
        default_toolchain: "uv",
        toolchains: &[
            ToolchainOption {
                id: "uv",
                label: "uv (python3 + uv)",
                packages: &["python3", "uv"],
                env: &[
                    ("UV_PYTHON_DOWNLOADS", r#""never""#),
                    ("UV_PYTHON", r#""${pkgs.python3}/bin/python3""#),
                ],
            },
            ToolchainOption {
                id: "poetry",
                label: "Poetry (python3 + poetry)",
                packages: &["python3", "poetry"],
                env: &[("POETRY_VIRTUALENVS_PREFER_ACTIVE_PYTHON", r#""true""#)],
            },
            ToolchainOption {
                id: "pdm",
                label: "PDM (python3 + pdm)",
                packages: &["python3", "pdm"],
                env: &[("PDM_PYTHON", r#""${pkgs.python3}/bin/python3""#)],
            },
            ToolchainOption {
                id: "pip",
                label: "pip / venv (python3 + pip + virtualenv)",
                packages: &[
                    "python3",
                    "python3Packages.pip",
                    "python3Packages.virtualenv",
                ],
                env: &[("PIP_DISABLE_PIP_VERSION_CHECK", r#""1""#)],
            },
            ToolchainOption {
                id: "conda",
                label: "conda-compatible (micromamba)",
                packages: &["micromamba"],
                env: &[],
            },
        ],
        manifests: &[
            ManifestRule {
                filename: "uv.lock",
                suggested_toolchain: Some("uv"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "poetry.lock",
                suggested_toolchain: Some("poetry"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "pdm.lock",
                suggested_toolchain: Some("pdm"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "environment.yml",
                suggested_toolchain: Some("conda"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "pyproject.toml",
                suggested_toolchain: Some("uv"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "Pipfile",
                suggested_toolchain: Some("pip"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "requirements.txt",
                suggested_toolchain: Some("pip"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: ".python-version",
                suggested_toolchain: None,
                extra_packages: &[],
            },
        ],
    },
    LanguageSpec {
        id: LanguageId::Cpp,
        display_name: "C / C++",
        extensions: &["c", "h", "cpp", "cc", "cxx", "hpp", "hh"],
        default_toolchain: "llvm",
        toolchains: &[
            ToolchainOption {
                id: "llvm",
                label: "LLVM / Clang (clang + lld + lldb)",
                packages: &["clang", "lld", "lldb"],
                env: &[("CC", r#""clang""#), ("CXX", r#""clang++""#)],
            },
            ToolchainOption {
                id: "gcc",
                label: "GCC (gcc + gdb + gnumake)",
                packages: &["gcc", "gdb", "gnumake"],
                env: &[],
            },
        ],
        manifests: &[
            ManifestRule {
                filename: "CMakeLists.txt",
                suggested_toolchain: None,
                extra_packages: &["cmake", "ninja", "pkg-config"],
            },
            ManifestRule {
                filename: "meson.build",
                suggested_toolchain: None,
                extra_packages: &["meson", "ninja", "pkg-config"],
            },
            ManifestRule {
                filename: "compile_commands.json",
                suggested_toolchain: None,
                extra_packages: &[],
            },
        ],
    },
    LanguageSpec {
        id: LanguageId::Rust,
        display_name: "Rust",
        extensions: &["rs"],
        default_toolchain: "nixpkgs",
        toolchains: &[
            ToolchainOption {
                id: "nixpkgs",
                label: "nixpkgs (rustc + cargo + rust-analyzer + clippy + rustfmt)",
                packages: &["rustc", "cargo", "rust-analyzer", "clippy", "rustfmt"],
                env: &[("RUST_SRC_PATH", r#""${pkgs.rustPlatform.rustLibSrc}""#)],
            },
            ToolchainOption {
                id: "rustup",
                label: "rustup (manage toolchains via rustup)",
                packages: &["rustup"],
                env: &[],
            },
        ],
        manifests: &[
            ManifestRule {
                filename: "rust-toolchain.toml",
                suggested_toolchain: Some("rustup"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "rust-toolchain",
                suggested_toolchain: Some("rustup"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "Cargo.toml",
                suggested_toolchain: None,
                extra_packages: &[],
            },
        ],
    },
    LanguageSpec {
        id: LanguageId::JavaScript,
        display_name: "JavaScript / TypeScript",
        extensions: &["js", "jsx", "ts", "tsx", "mjs", "cjs"],
        default_toolchain: "npm",
        toolchains: &[
            ToolchainOption {
                id: "npm",
                label: "Node.js + npm (nodejs)",
                packages: &["nodejs"],
                env: &[],
            },
            ToolchainOption {
                id: "pnpm",
                label: "Node.js + pnpm (nodejs + pnpm)",
                packages: &["nodejs", "pnpm"],
                env: &[],
            },
            ToolchainOption {
                id: "bun",
                label: "Bun (bun)",
                packages: &["bun"],
                env: &[],
            },
            ToolchainOption {
                id: "yarn",
                label: "Node.js + Yarn (nodejs + yarn)",
                packages: &["nodejs", "yarn"],
                env: &[],
            },
            ToolchainOption {
                id: "deno",
                label: "Deno (deno)",
                packages: &["deno"],
                env: &[("DENO_NO_UPDATE_CHECK", r#""1""#)],
            },
        ],
        manifests: &[
            ManifestRule {
                filename: "deno.json",
                suggested_toolchain: Some("deno"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "deno.jsonc",
                suggested_toolchain: Some("deno"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "bun.lockb",
                suggested_toolchain: Some("bun"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "bun.lock",
                suggested_toolchain: Some("bun"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "pnpm-lock.yaml",
                suggested_toolchain: Some("pnpm"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "yarn.lock",
                suggested_toolchain: Some("yarn"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "package.json",
                suggested_toolchain: Some("npm"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "tsconfig.json",
                suggested_toolchain: None,
                extra_packages: &["typescript"],
            },
        ],
    },
    LanguageSpec {
        id: LanguageId::Go,
        display_name: "Go",
        extensions: &["go"],
        default_toolchain: "go",
        toolchains: &[ToolchainOption {
            id: "go",
            label: "Go (go + gopls)",
            packages: &["go", "gopls"],
            env: &[("GOTOOLCHAIN", r#""local""#)],
        }],
        manifests: &[
            ManifestRule {
                filename: "go.mod",
                suggested_toolchain: Some("go"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: ".golangci.yml",
                suggested_toolchain: None,
                extra_packages: &["golangci-lint"],
            },
            ManifestRule {
                filename: ".golangci.yaml",
                suggested_toolchain: None,
                extra_packages: &["golangci-lint"],
            },
        ],
    },
    LanguageSpec {
        id: LanguageId::Zig,
        display_name: "Zig",
        extensions: &["zig"],
        default_toolchain: "zig",
        toolchains: &[ToolchainOption {
            id: "zig",
            label: "Zig (zig + zls)",
            packages: &["zig", "zls"],
            env: &[],
        }],
        manifests: &[
            ManifestRule {
                filename: "build.zig",
                suggested_toolchain: Some("zig"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "build.zig.zon",
                suggested_toolchain: Some("zig"),
                extra_packages: &[],
            },
        ],
    },
    LanguageSpec {
        id: LanguageId::Java,
        display_name: "Java",
        extensions: &["java"],
        default_toolchain: "maven",
        toolchains: &[
            ToolchainOption {
                id: "maven",
                label: "JDK 21 + Maven (jdk21 + maven)",
                packages: &["jdk21", "maven"],
                env: &[("JAVA_HOME", r#""${pkgs.jdk21.home}""#)],
            },
            ToolchainOption {
                id: "gradle",
                label: "JDK 21 + Gradle (jdk21 + gradle)",
                packages: &["jdk21", "gradle"],
                env: &[("JAVA_HOME", r#""${pkgs.jdk21.home}""#)],
            },
            ToolchainOption {
                id: "jdk",
                label: "JDK 21 only (jdk21)",
                packages: &["jdk21"],
                env: &[("JAVA_HOME", r#""${pkgs.jdk21.home}""#)],
            },
        ],
        manifests: &[
            ManifestRule {
                filename: "pom.xml",
                suggested_toolchain: Some("maven"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "build.gradle",
                suggested_toolchain: Some("gradle"),
                extra_packages: &[],
            },
            ManifestRule {
                filename: "build.gradle.kts",
                suggested_toolchain: Some("gradle"),
                extra_packages: &[],
            },
        ],
    },
];

pub fn find_by_extension(ext: &str) -> Option<&'static LanguageSpec> {
    REGISTRY
        .iter()
        .find(|spec| spec.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

pub fn find_tool_by_extension(ext: &str) -> Option<&'static ToolSpec> {
    TOOL_REGISTRY
        .iter()
        .find(|tool| tool.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

pub fn print_supported_list() {
    println!("Supported languages and toolchains:\n");
    for spec in REGISTRY {
        println!(
            "  {}  [extensions: {}]",
            spec.display_name,
            spec.extensions.join(", ")
        );
        for tc in spec.toolchains {
            let default_tag = if tc.id == spec.default_toolchain {
                " [default]"
            } else {
                ""
            };
            let env_tag = if tc.env.is_empty() {
                String::new()
            } else {
                let names: Vec<&str> = tc.env.iter().map(|(name, _)| *name).collect();
                format!(" (env: {})", names.join(", "))
            };
            println!(
                "    - {:<8} -> {}{}{}",
                tc.id,
                tc.packages.join(", "),
                env_tag,
                default_tag
            );
        }
        println!();
    }

    println!("Supported dev tools (auto-detected by manifest/extension):\n");
    for tool in TOOL_REGISTRY {
        let mut triggers: Vec<&str> = Vec::new();
        triggers.extend_from_slice(tool.manifests);
        for ext in tool.extensions {
            triggers.push(ext);
        }
        println!(
            "  {:<20} -> {} [triggers: {}]",
            tool.display_name,
            tool.packages.join(", "),
            triggers.join(", ")
        );
    }
    println!();
}
