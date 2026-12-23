//! ai-draft.rs -- from a source tree to a `.run` manifest.
//!
//! Detects the build system a cloned repository uses (Cargo, Make, npm,
//! Meson, CMake), then drafts the manifest in the same block language as
//! the hand-written specs: title, summary, description, identity, origin,
//! forge stages, deliver, proof and notes. The draft is best effort: when
//! it is wrong the apply fails and the AI correction loop in
//! `ai-command` gets the log and this manifest and rewrites it.

use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// The draft

/// One delivery line: a file or a whole tree, from the source tree to a
/// path under the package prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deliver {
    pub from: String,
    pub to: String,
    pub tree: bool,
}

/// What drafting produced: the manifest text plus what it promises, so a
/// successful apply can be verified without re-reading the manifest.
#[derive(Debug, Clone)]
pub struct Draft {
    pub name: String,
    pub version: String,
    pub build_system: &'static str,
    pub manifest: String,
    pub delivered: Vec<Deliver>,
}

// ---------------------------------------------------------------------------
// Names

/// A package name from a repository name: lowercase letters, digits and
/// single dashes, never starting with a digit.
pub fn package_name(repo: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in repo.chars() {
        if c.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c.to_ascii_lowercase());
        } else {
            dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    let out = if out.is_empty() {
        "ai-package".to_string()
    } else {
        out
    };
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        format!("pkg-{out}")
    } else {
        out
    }
}

fn clean_version(version: &str) -> String {
    let version = version.trim().trim_start_matches('v');
    if version.is_empty() {
        "0.1.0".to_string()
    } else {
        version.to_string()
    }
}

// ---------------------------------------------------------------------------
// Detection

/// The build system a source tree uses, in priority order.
pub fn detect_build_system(source: &Path) -> Option<&'static str> {
    if source.join("Cargo.toml").is_file() {
        Some("cargo")
    } else if source.join("Makefile").is_file() || source.join("makefile").is_file() {
        Some("make")
    } else if source.join("package.json").is_file() {
        Some("npm")
    } else if source.join("meson.build").is_file() {
        Some("meson")
    } else if source.join("CMakeLists.txt").is_file() {
        Some("cmake")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Drafting

/// Draft the manifest for a source tree. `url` is kept only in the notes.
pub fn draft(
    source: &Path,
    owner: &str,
    repo: &str,
    url: &str,
    name: &str,
) -> Result<Draft, String> {
    let build_system = detect_build_system(source).ok_or_else(|| {
        format!(
            "no supported build system in {} (looked for Cargo.toml, Makefile, package.json, meson.build, CMakeLists.txt)",
            source.display()
        )
    })?;
    let origin = source.to_string_lossy().into_owned();
    let home = format!("github.com/{owner}/{repo}");
    match build_system {
        "cargo" => draft_cargo(source, name, &origin, &home, url),
        "make" => draft_make(source, name, &origin, &home, url),
        "npm" => draft_npm(source, name, &origin, &home, url),
        "meson" => draft_meson(source, name, &origin, &home, url),
        _ => draft_cmake(source, name, &origin, &home, url),
    }
}

// ---------------------------------------------------------------------------
// Cargo

struct CargoScan {
    bins: Vec<String>,
    package_names: Vec<String>,
    version: Option<String>,
    workspace: bool,
}

fn cargo_manifests(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if matches!(name.as_str(), ".git" | "node_modules") || name.starts_with("target") {
                continue;
            }
            cargo_manifests(&path, out, depth + 1);
        } else if name == "Cargo.toml" {
            out.push(path);
        }
    }
}

fn scan_cargo(source: &Path) -> CargoScan {
    let mut manifests = Vec::new();
    cargo_manifests(source, &mut manifests, 0);
    manifests.sort();
    let mut scan = CargoScan {
        bins: Vec::new(),
        package_names: Vec::new(),
        version: None,
        workspace: false,
    };
    for manifest in &manifests {
        let Ok(text) = fs::read_to_string(manifest) else {
            continue;
        };
        let dir = manifest.parent().unwrap_or(source);
        let mut section = String::new();
        let mut package: Option<String> = None;
        let mut version: Option<String> = None;
        let mut own_bins: Vec<String> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                section = line
                    .trim_matches(|c| c == '[' || c == ']')
                    .trim()
                    .to_string();
                if section == "workspace" {
                    scan.workspace = true;
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim().trim_matches('"');
            match section.as_str() {
                "package" => match key {
                    "name" => package = Some(value.to_string()),
                    "version" if !value.starts_with('{') => version = Some(value.to_string()),
                    _ => {}
                },
                "bin" if key == "name" => own_bins.push(value.to_string()),
                _ => {}
            }
        }
        if let Some(package) = package {
            if dir.join("src/main.rs").is_file() && own_bins.is_empty() {
                own_bins.push(package.clone());
            }
            scan.package_names.push(package);
        }
        scan.bins.extend(own_bins);
        if scan.version.is_none() && version.is_some() {
            scan.version = version;
        }
    }
    scan.bins.sort();
    scan.bins.dedup();
    scan.package_names.sort();
    scan.package_names.dedup();
    scan
}

fn draft_cargo(
    source: &Path,
    name: &str,
    origin: &str,
    home: &str,
    url: &str,
) -> Result<Draft, String> {
    let scan = scan_cargo(source);
    let version = clean_version(scan.version.as_deref().unwrap_or("0.1.0"));

    let mut build = vec![
        "cargo build",
        "--release",
        "--target-dir",
        "target",
        "--manifest-path",
        "Cargo.toml",
    ]
    .into_iter()
    .map(str::to_string)
    .collect::<Vec<_>>();
    if scan.workspace && scan.package_names.len() > 1 {
        build.push("--workspace".to_string());
    }

    let mut bins = scan.bins.clone();
    if bins.is_empty() && scan.package_names.len() == 1 {
        bins.push(scan.package_names[0].clone());
    }

    let mut delivered = Vec::new();
    if bins.is_empty() {
        delivered.push(Deliver {
            from: "target/release".to_string(),
            to: "bin".to_string(),
            tree: true,
        });
    } else {
        for bin in &bins {
            delivered.push(Deliver {
                from: format!("target/release/{bin}"),
                to: format!("bin/{bin}"),
                tree: false,
            });
        }
    }

    let parts = Parts {
        name,
        version: version.as_str(),
        summary: format!("Build and install {name} from {home}."),
        description: format!("Drafted by `runpm ai` from {url}."),
        license: "mit",
        home,
        origin,
        stages: vec![Stage {
            title: "cargo build".to_string(),
            commands: vec![build],
        }],
        deliver: delivered.clone(),
        notes: format!(
            "Drafted by runpm ai from {url}; a Cargo repository. The AI loop rewrites it when the build or the delivery fails."
        ),
    };
    let manifest = render(&parts);
    Ok(Draft {
        name: name.to_string(),
        version,
        build_system: "cargo",
        manifest,
        delivered,
    })
}

// ---------------------------------------------------------------------------
// Make

fn draft_make(
    source: &Path,
    name: &str,
    origin: &str,
    home: &str,
    url: &str,
) -> Result<Draft, String> {
    let makefile = fs::read_to_string(source.join("Makefile"))
        .or_else(|_| fs::read_to_string(source.join("makefile")))
        .unwrap_or_default();
    let has_install = makefile.lines().any(|line| {
        line.trim_start().starts_with("install:") || line.trim_start().starts_with("install ")
    });
    let stage = source.join("_ai_stage");
    let stage_text = stage.to_string_lossy().into_owned();

    let mut commands = vec![vec!["make".to_string(), "-j6".to_string()]];
    let mut delivered = Vec::new();
    if has_install {
        commands.push(vec![
            "make".to_string(),
            "install".to_string(),
            format!("PREFIX={stage_text}"),
        ]);
        delivered.push(Deliver {
            from: "_ai_stage".to_string(),
            to: ".".to_string(),
            tree: true,
        });
    } else if source.join("bin").is_dir() {
        delivered.push(Deliver {
            from: "bin".to_string(),
            to: "bin".to_string(),
            tree: true,
        });
    } else {
        delivered.push(Deliver {
            from: ".".to_string(),
            to: format!("share/{name}"),
            tree: true,
        });
    }

    let parts = Parts {
        name,
        version: "0.1.0",
        summary: format!("Build and install {name} from {home}."),
        description: format!("Drafted by `runpm ai` from {url}."),
        license: "unknown",
        home,
        origin,
        stages: vec![Stage {
            title: "make".to_string(),
            commands,
        }],
        deliver: delivered.clone(),
        notes: format!(
            "Drafted by runpm ai from {url}; a Makefile repository{}. The AI loop rewrites it when the build or the delivery fails.",
            if has_install {
                " with an install target"
            } else {
                " without an install target, so the whole tree is delivered"
            }
        ),
    };
    Ok(Draft {
        name: name.to_string(),
        version: "0.1.0".to_string(),
        build_system: "make",
        manifest: render(&parts),
        delivered,
    })
}

// ---------------------------------------------------------------------------
// npm

fn draft_npm(
    source: &Path,
    name: &str,
    origin: &str,
    home: &str,
    url: &str,
) -> Result<Draft, String> {
    let package = fs::read_to_string(source.join("package.json")).unwrap_or_default();
    let has_build = package.contains("\"build\"");
    let version =
        clean_version(&json_string(&package, "version").unwrap_or_else(|| "0.1.0".to_string()));
    let stage = source.join("_ai_stage");
    let stage_text = stage.to_string_lossy().into_owned();

    let mut commands = vec![vec!["npm".to_string(), "install".to_string()]];
    if has_build {
        commands.push(vec![
            "npm".to_string(),
            "run".to_string(),
            "build".to_string(),
        ]);
    }
    commands.push(vec![
        "npm".to_string(),
        "install".to_string(),
        "-g".to_string(),
        "--prefix".to_string(),
        stage_text,
        ".".to_string(),
    ]);
    let delivered = vec![Deliver {
        from: "_ai_stage".to_string(),
        to: ".".to_string(),
        tree: true,
    }];

    let parts = Parts {
        name,
        version: version.as_str(),
        summary: format!("Build and install {name} from {home}."),
        description: format!("Drafted by `runpm ai` from {url}."),
        license: "unknown",
        home,
        origin,
        stages: vec![Stage {
            title: "npm".to_string(),
            commands,
        }],
        deliver: delivered.clone(),
        notes: format!("Drafted by runpm ai from {url}; a Node package installed into a prefix."),
    };
    let manifest = render(&parts);
    Ok(Draft {
        name: name.to_string(),
        version,
        build_system: "npm",
        manifest,
        delivered,
    })
}

/// One `"key": "value"` of a JSON text, without a JSON parser.
fn json_string(text: &str, key: &str) -> Option<String> {
    let marker = format!("\"{key}\"");
    let rest = &text[text.find(marker.as_str())? + marker.len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest.split('"').next().unwrap_or_default().to_string())
}

// ---------------------------------------------------------------------------
// Meson

fn draft_meson(
    source: &Path,
    name: &str,
    origin: &str,
    home: &str,
    url: &str,
) -> Result<Draft, String> {
    let stage = source.join("_ai_stage");
    let stage_text = stage.to_string_lossy().into_owned();
    let commands = vec![
        vec![
            "meson".to_string(),
            "setup".to_string(),
            "build".to_string(),
            format!("--prefix={stage_text}"),
        ],
        vec!["ninja".to_string(), "-C".to_string(), "build".to_string()],
        vec![
            "ninja".to_string(),
            "-C".to_string(),
            "build".to_string(),
            "install".to_string(),
        ],
    ];
    let delivered = vec![Deliver {
        from: "_ai_stage".to_string(),
        to: ".".to_string(),
        tree: true,
    }];
    let parts = Parts {
        name,
        version: "0.1.0",
        summary: format!("Build and install {name} from {home}."),
        description: format!("Drafted by `runpm ai` from {url}."),
        license: "unknown",
        home,
        origin,
        stages: vec![Stage {
            title: "meson".to_string(),
            commands,
        }],
        deliver: delivered.clone(),
        notes: format!("Drafted by runpm ai from {url}; a Meson project installed into a prefix."),
    };
    Ok(Draft {
        name: name.to_string(),
        version: "0.1.0".to_string(),
        build_system: "meson",
        manifest: render(&parts),
        delivered,
    })
}

// ---------------------------------------------------------------------------
// CMake

fn draft_cmake(
    source: &Path,
    name: &str,
    origin: &str,
    home: &str,
    url: &str,
) -> Result<Draft, String> {
    let stage = source.join("_ai_stage");
    let stage_text = stage.to_string_lossy().into_owned();
    let commands = vec![
        vec![
            "cmake".to_string(),
            "-S".to_string(),
            ".".to_string(),
            "-B".to_string(),
            "build".to_string(),
            format!("-DCMAKE_INSTALL_PREFIX={stage_text}"),
        ],
        vec![
            "cmake".to_string(),
            "--build".to_string(),
            "build".to_string(),
            "-j6".to_string(),
        ],
        vec![
            "cmake".to_string(),
            "--install".to_string(),
            "build".to_string(),
        ],
    ];
    let delivered = vec![Deliver {
        from: "_ai_stage".to_string(),
        to: ".".to_string(),
        tree: true,
    }];
    let parts = Parts {
        name,
        version: "0.1.0",
        summary: format!("Build and install {name} from {home}."),
        description: format!("Drafted by `runpm ai` from {url}."),
        license: "unknown",
        home,
        origin,
        stages: vec![Stage {
            title: "cmake".to_string(),
            commands,
        }],
        deliver: delivered.clone(),
        notes: format!("Drafted by runpm ai from {url}; a CMake project installed into a prefix."),
    };
    Ok(Draft {
        name: name.to_string(),
        version: "0.1.0".to_string(),
        build_system: "cmake",
        manifest: render(&parts),
        delivered,
    })
}

// ---------------------------------------------------------------------------
// Rendering

struct Stage {
    title: String,
    commands: Vec<Vec<String>>,
}

struct Parts<'a> {
    name: &'a str,
    version: &'a str,
    summary: String,
    description: String,
    license: &'a str,
    home: &'a str,
    origin: &'a str,
    stages: Vec<Stage>,
    deliver: Vec<Deliver>,
    notes: String,
}

fn render(parts: &Parts<'_>) -> String {
    let mut out = String::new();
    out.push_str("title start\nkind: package\n");
    out.push_str(parts.name);
    out.push_str("\ntitle end\n\n");

    out.push_str("summary start\n");
    out.push_str(&parts.summary);
    out.push_str("\nsummary end\n\n");

    out.push_str("description start\n");
    out.push_str(&parts.description);
    out.push_str("\ndescription end\n\n");

    out.push_str("identity start\n");
    out.push_str(&format!("  version {}\n", parts.version));
    out.push_str(&format!("  license {}\n", parts.license));
    out.push_str(&format!("  home {}\n", parts.home));
    out.push_str("identity end\n\n");

    out.push_str("origin start\n");
    out.push_str(&format!("  local {}\n", parts.origin));
    out.push_str("origin end\n\n");

    out.push_str("forge start\n");
    for stage in &parts.stages {
        out.push_str("  stage start\n");
        out.push_str(&format!("  {}\n", stage.title));
        for command in &stage.commands {
            let mut parts = command.iter();
            let Some(program) = parts.next() else {
                continue;
            };
            // The head keeps the program and its bare subcommand
            // (`cargo build`, `make install`); flags go on their own
            // deeper lines, exactly like the hand-written specs.
            let mut head = program.to_string();
            let mut args: Vec<&String> = Vec::new();
            for part in parts {
                if args.is_empty() && !part.starts_with('-') {
                    head.push(' ');
                    head.push_str(part);
                } else {
                    args.push(part);
                }
            }
            out.push_str(&format!("    {}\n", head));
            for arg in args {
                out.push_str(&format!("      {}\n", arg));
            }
        }
        out.push_str("  stage end\n");
    }
    out.push_str("forge end\n\n");

    out.push_str("deliver start\n");
    for item in &parts.deliver {
        if item.tree {
            out.push_str(&format!("  tree {}\n", item.from));
        } else {
            out.push_str(&format!("  {}\n", item.from));
        }
        out.push_str(&format!("    -> {}\n", item.to));
    }
    out.push_str("deliver end\n\n");

    out.push_str("proof start\n  true\nproof end\n\n");

    out.push_str("notes start\n");
    out.push_str(&parts.notes);
    out.push_str("\nnotes end\n");
    out
}

// ---------------------------------------------------------------------------
// Reading a manifest back (the AI loop rewrites them)

/// The package name in a manifest: the first title line that is not
/// `kind:` or `tags:`.
pub fn manifest_name(manifest: &str) -> Option<String> {
    let mut in_title = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line == "title start" {
            in_title = true;
        } else if line == "title end" {
            break;
        } else if in_title
            && !line.is_empty()
            && !line.starts_with("kind:")
            && !line.starts_with("tags:")
        {
            return Some(line.to_string());
        }
    }
    None
}

/// The delivery lines of a manifest, in order.
pub fn manifest_deliveries(manifest: &str) -> Vec<Deliver> {
    let mut out = Vec::new();
    let mut in_deliver = false;
    let mut pending: Option<(String, bool)> = None;
    for line in manifest.lines() {
        let line = line.trim();
        if line == "deliver start" {
            in_deliver = true;
        } else if line == "deliver end" {
            break;
        } else if in_deliver && !line.is_empty() {
            if let Some(to) = line.strip_prefix("-> ") {
                if let Some((from, tree)) = pending.take() {
                    out.push(Deliver {
                        from,
                        to: to.trim().to_string(),
                        tree,
                    });
                }
            } else if let Some(from) = line.strip_prefix("tree ") {
                pending = Some((from.trim().to_string(), true));
            } else {
                pending = Some((line.to_string(), false));
            }
        }
    }
    out
}

/// Pull a manifest out of an AI answer: a fenced block when there is one,
/// otherwise the first `title start` through the last `notes end`.
pub fn extract_manifest(answer: &str) -> Option<String> {
    let mut blocks: Vec<String> = Vec::new();
    let mut block: Option<String> = None;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            if let Some(text) = block.take() {
                blocks.push(text);
            } else {
                block = Some(String::new());
            }
            continue;
        }
        if let Some(text) = block.as_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    if let Some(text) = block {
        blocks.push(text);
    }
    if let Some(text) = blocks.into_iter().find(|text| text.contains("title start")) {
        return Some(text);
    }
    let start = answer.find("title start")?;
    let rest = &answer[start..];
    let end = rest.rfind("notes end")?;
    Some(rest[..end + "notes end".len()].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_clean() {
        assert_eq!(package_name("Hello_World"), "hello-world");
        assert_eq!(package_name("--a--b--"), "a-b");
        assert_eq!(package_name("123tool"), "pkg-123tool");
        assert_eq!(package_name("..."), "ai-package");
    }

    #[test]
    fn the_manifest_round_trips_its_name_and_deliveries() {
        let parts = Parts {
            name: "demo",
            version: "1.2.3",
            summary: "A demo.".to_string(),
            description: "A demo package.".to_string(),
            license: "mit",
            home: "github.com/owner/demo",
            origin: "/tmp/demo",
            stages: vec![Stage {
                title: "build".to_string(),
                commands: vec![vec!["cargo".to_string(), "build".to_string()]],
            }],
            deliver: vec![Deliver {
                from: "target/release/demo".to_string(),
                to: "bin/demo".to_string(),
                tree: false,
            }],
            notes: "A note.".to_string(),
        };
        let text = render(&parts);
        assert_eq!(manifest_name(&text).as_deref(), Some("demo"));
        let deliveries = manifest_deliveries(&text);
        assert_eq!(deliveries.len(), 1);
        assert_eq!(deliveries[0].to, "bin/demo");
    }

    #[test]
    fn a_cargo_tree_gets_a_cargo_manifest() {
        let root = std::env::temp_dir().join(format!("runpm-ai-draft-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.4.0\"\n\n[[bin]]\nname = \"demo\"\npath = \"src/main.rs\"\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        let draft = draft(
            &root,
            "owner",
            "demo",
            "https://github.com/owner/demo",
            "demo",
        )
        .unwrap();
        assert_eq!(draft.build_system, "cargo");
        assert_eq!(draft.version, "0.4.0");
        assert!(draft.manifest.contains("cargo build"));
        assert!(draft.manifest.contains("bin/demo"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_build_system_is_refused() {
        let root = std::env::temp_dir().join(format!("runpm-ai-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        assert!(
            draft(
                &root,
                "owner",
                "empty",
                "https://github.com/owner/empty",
                "empty"
            )
            .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_supported_marker_is_detected() {
        let root = std::env::temp_dir().join(format!("runpm-ai-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for (marker, expected) in [
            ("Cargo.toml", "cargo"),
            ("Makefile", "make"),
            ("package.json", "npm"),
            ("meson.build", "meson"),
            ("CMakeLists.txt", "cmake"),
        ] {
            fs::write(root.join(marker), "").unwrap();
            assert_eq!(detect_build_system(&root), Some(expected), "{marker}");
            // Cargo wins over everything else, so clear the tree for the
            // next, weaker marker.
            fs::remove_file(root.join(marker)).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_makefile_without_install_delivers_the_tree() {
        let root = std::env::temp_dir().join(format!("runpm-ai-make-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Makefile"), "all:\n\tcc -o tool tool.c\n").unwrap();
        let draft = draft(
            &root,
            "owner",
            "tool",
            "https://github.com/owner/tool",
            "tool",
        )
        .unwrap();
        assert_eq!(draft.build_system, "make");
        assert!(draft.manifest.contains("make"));
        assert!(draft.manifest.contains("share/tool"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn extracts_a_fenced_manifest_from_an_answer() {
        let answer = "Here you go:\n```\ntitle start\nkind: package\ndemo\ntitle end\nnotes start\nn\nnotes end\n```\nDone.";
        let manifest = extract_manifest(answer).unwrap();
        assert!(manifest.starts_with("title start"));
        assert!(manifest.contains("notes end"));
        assert!(!manifest.contains("```"));
    }

    #[test]
    fn extracts_an_unfenced_manifest_from_an_answer() {
        let answer =
            "prefix title start\nkind: package\ndemo\ntitle end\nnotes start\nn\nnotes end\nsuffix";
        let manifest = extract_manifest(answer).unwrap();
        assert!(manifest.starts_with("title start"));
        assert!(manifest.ends_with("notes end"));
    }
}
