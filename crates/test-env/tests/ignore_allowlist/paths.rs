//! Where a test lives as cargo sees it: its package, its test target and its full path inside
//! that target (`module::submodule::test_name`), which is the name `--exact` must be given.
//!
//! The module path comes from the file's place in its crate (`src/a/b.rs` is `a::b`,
//! `src/a/mod.rs` is `a`, `tests/x/y.rs` is `y` in the `x` target), from a
//! `#[path = "..."] mod name;` declaration that loads the file from elsewhere, and from the
//! inline `mod name { ... }` blocks around the test.

use crate::scan::PathMod;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The files that a module declaration loads: file -> (declaring file, module path the
/// declaration gives it below the declaring file's own). Both `#[path = "..."] mod name;` and
/// a plain `mod name;` are read, so a child of a file loaded through `#[path]` gets its real
/// path; a file no declaration reaches falls back to its place in the crate.
pub struct ModuleIndex {
    declared: BTreeMap<String, (String, Vec<String>)>,
}

/// One file's module declarations: (file, its `#[path]` declarations, its plain `mod name;`
/// declarations).
pub type Declarations = (String, Vec<PathMod>, Vec<Vec<String>>);

impl ModuleIndex {
    /// Builds the index; files are paths relative to `root`.
    pub fn new(root: &Path, declarations: &[Declarations]) -> Self {
        let mut declared = BTreeMap::new();
        for (file, path_mods, _) in declarations {
            let folder = Path::new(file).parent().unwrap_or(Path::new(""));
            for m in path_mods {
                let target = normalize(&folder.join(&m.path));
                declared.insert(target, (file.clone(), m.module.clone()));
            }
        }
        let path_loaded: Vec<String> = declared.keys().cloned().collect();
        for (file, _, children) in declarations {
            let base = child_base(root, file, path_loaded.contains(file));
            for module in children {
                let stem = base.join(module.join("/"));
                for candidate in [stem.with_extension("rs"), stem.join("mod.rs")] {
                    declared
                        .entry(normalize(&candidate))
                        .or_insert_with(|| (file.clone(), module.clone()));
                }
            }
        }
        ModuleIndex { declared }
    }

    /// The module path of `file` inside its test target.
    pub fn module_of(&self, root: &Path, file: &str) -> Vec<String> {
        self.module_of_at(root, file, 0)
    }

    fn module_of_at(&self, root: &Path, file: &str, depth: usize) -> Vec<String> {
        // A chain of declarations deeper than this is a loop; the location answer is used.
        if let Some((parent, module)) = self.declared.get(file).filter(|_| depth < 32) {
            let mut path = self.module_of_at(root, parent, depth + 1);
            path.extend(module.iter().cloned());
            return path;
        }
        location_module(root, file)
    }
}

/// The package and target a file belongs to.
pub struct Target {
    pub package: String,
    /// `--test <stem>`, `--lib`, or `None` for a binary or another target.
    pub selector: Option<String>,
}

/// The package and target of `file`, or `None` when no `Cargo.toml` with a `[package]` table
/// is above it.
pub fn target_of(root: &Path, file: &str) -> Option<Target> {
    let (crate_dir, package) = owning_package(root, file)?;
    let inner = inner_path(file, &crate_dir);
    let selector = if let Some(rest) = inner.strip_prefix("tests/") {
        let stem = rest
            .split('/')
            .next()
            .unwrap_or(rest)
            .trim_end_matches(".rs");
        Some(format!("--test {stem}"))
    } else if inner.starts_with("src/") && !inner.starts_with("src/bin/") && inner != "src/main.rs"
    {
        Some("--lib".to_string())
    } else {
        None
    };
    Some(Target { package, selector })
}

/// The folder a file's plain `mod name;` children live in: its own folder for `mod.rs`, a crate
/// or target root and a file loaded through `#[path]` (checked with rustc), else a folder named
/// after the file.
fn child_base(root: &Path, file: &str, path_loaded: bool) -> PathBuf {
    let path = Path::new(file);
    let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let inner = match owning_package(root, file) {
        Some((crate_dir, _)) => inner_path(file, &crate_dir),
        None => file.to_string(),
    };
    let parts: Vec<&str> = inner.split('/').collect();
    let target_root = matches!(
        parts.as_slice(),
        ["tests" | "benches" | "examples", _] | ["src", "bin", _] | ["build.rs"]
    );
    if path_loaded || target_root || ["mod.rs", "lib.rs", "main.rs"].contains(&name.as_str()) {
        folder
    } else {
        folder.join(name.trim_end_matches(".rs"))
    }
}

/// The module path from the file's place in its crate alone.
fn location_module(root: &Path, file: &str) -> Vec<String> {
    let inner = match owning_package(root, file) {
        Some((crate_dir, _)) => inner_path(file, &crate_dir),
        None => file.to_string(),
    };
    let parts: Vec<&str> = inner.split('/').collect();
    // The parts below the target's root folder, and the names of its root file.
    let (below, roots): (&[&str], &[&str]) = match parts.as_slice() {
        ["src", "bin", rest @ ..] if rest.len() > 1 => (&rest[1..], &["main.rs"]),
        ["src", "bin", _] => (&[], &[]),
        ["src", rest @ ..] => (rest, &["lib.rs", "main.rs"]),
        ["tests" | "benches" | "examples", _] => (&[], &[]),
        ["tests" | "benches" | "examples", _, rest @ ..] => (rest, &["main.rs"]),
        other => (other, &[]),
    };
    if below.len() == 1 && roots.contains(&below[0]) {
        return Vec::new();
    }
    let mut module: Vec<String> = below.iter().map(|p| p.to_string()).collect();
    if let Some(last) = module.pop() {
        if last != "mod.rs" {
            module.push(last.trim_end_matches(".rs").to_string());
        }
    }
    module
}

fn inner_path(file: &str, crate_dir: &str) -> String {
    file.strip_prefix(crate_dir)
        .unwrap_or(file)
        .trim_start_matches('/')
        .to_string()
}

/// The crate folder (relative to `root`) and package name of the nearest `Cargo.toml` with a
/// `[package]` table above `file`.
fn owning_package(root: &Path, file: &str) -> Option<(String, String)> {
    let mut dir = Path::new(file).parent();
    while let Some(d) = dir {
        if let Ok(text) = fs::read_to_string(root.join(d).join("Cargo.toml")) {
            if let Some(package) = package_name(&text) {
                return Some((d.to_string_lossy().replace('\\', "/"), package));
            }
        }
        dir = d.parent();
    }
    None
}

/// The `name` of the `[package]` table.
fn package_name(cargo_toml: &str) -> Option<String> {
    let mut in_package = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(value) = line.strip_prefix("name").map(str::trim_start) {
            if let Some(value) = value.strip_prefix('=') {
                return Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

/// `a/./b/../c.rs` as `a/c.rs`, with forward slashes.
fn normalize(path: &Path) -> String {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.to_string_lossy().replace('\\', "/")
}

#[test]
fn module_paths_follow_the_file_layout() {
    let root = Path::new("/nonexistent-root-for-module-paths");
    for (file, want) in [
        ("src/lib.rs", ""),
        ("src/main.rs", ""),
        ("src/a.rs", "a"),
        ("src/a/mod.rs", "a"),
        ("src/a/b/c.rs", "a::b::c"),
        ("src/bin/tool.rs", ""),
        ("src/bin/tool/main.rs", ""),
        ("src/bin/tool/x.rs", "x"),
        ("tests/big.rs", ""),
        ("tests/big/main.rs", ""),
        ("tests/big/kit.rs", "kit"),
        ("tests/big/kit/mod.rs", "kit"),
    ] {
        assert_eq!(location_module(root, file).join("::"), want, "{file}");
    }
}
