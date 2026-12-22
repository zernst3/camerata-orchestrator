//! Writes `$OUT_DIR/own_parts.json`, Camerata's own dependency list (#1078): every crate of
//! `Cargo.lock`, the pinned eslint packages (`package-lock.json`), the pinned semgrep Python
//! packages (`requirements.txt`) and the advisory exceptions of `deny.toml`. The pinned tools and
//! runtimes are compiled into the crate already (`pinned_tools::pins`); `own_parts.rs` adds them.
//!
//! Any file that cannot be read or parsed fails the build: a build must never carry a short or
//! empty list, because advisories are matched against it.

use std::collections::BTreeSet;
use std::path::Path;

pub fn main() {
    let manifest = env("CARGO_MANIFEST_DIR");
    let root = Path::new(&manifest).join("../..");
    let cargo_lock = root.join("Cargo.lock");
    let deny = root.join("deny.toml");
    let package_lock = Path::new(&manifest).join("assets/eslint/package-lock.json");
    let requirements = Path::new(&manifest).join("assets/semgrep/requirements.txt");

    let mut parts = BTreeSet::new();
    crates(&read(&cargo_lock), &mut parts);
    npm(&read(&package_lock), &mut parts);
    pypi(&read(&requirements), &mut parts);
    let parts: Vec<serde_json::Value> = parts
        .into_iter()
        .map(|(ecosystem, name, version, source)| {
            serde_json::json!({
                "ecosystem": ecosystem, "name": name, "version": version, "source": source,
            })
        })
        .collect();
    let out = serde_json::json!({
        "parts": parts,
        "build_exceptions": exceptions(&read(&deny)),
    });
    let out_file = Path::new(&env("OUT_DIR")).join("own_parts.json");
    std::fs::write(&out_file, out.to_string())
        .unwrap_or_else(|e| panic!("{}: {e}", out_file.display()));
}

type Parts = BTreeSet<(&'static str, String, String, Option<String>)>;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn read(path: &Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn text(value: Option<&toml::Value>, what: &str) -> String {
    value
        .and_then(toml::Value::as_str)
        .unwrap_or_else(|| panic!("{what} is missing"))
        .to_string()
}

fn crates(cargo_lock: &str, out: &mut Parts) {
    let lock: toml::Value =
        toml::from_str(cargo_lock).unwrap_or_else(|e| panic!("Cargo.lock: {e}"));
    let packages = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .unwrap_or_else(|| panic!("Cargo.lock lists no package"));
    for p in packages {
        out.insert((
            "crates.io",
            text(p.get("name"), "a package name in Cargo.lock"),
            text(p.get("version"), "a package version in Cargo.lock"),
            p.get("source")
                .and_then(toml::Value::as_str)
                .map(str::to_string),
        ));
    }
}

fn npm(package_lock: &str, out: &mut Parts) {
    let lock: serde_json::Value =
        serde_json::from_str(package_lock).unwrap_or_else(|e| panic!("package-lock.json: {e}"));
    let packages = lock
        .get("packages")
        .and_then(serde_json::Value::as_object)
        .unwrap_or_else(|| panic!("package-lock.json lists no packages"));
    // The empty path is the tooling project itself.
    for (path, entry) in packages.iter().filter(|(path, _)| !path.is_empty()) {
        let name = entry.get("name").and_then(serde_json::Value::as_str);
        let name = name.or_else(|| path.rsplit("node_modules/").next());
        let version = entry.get("version").and_then(serde_json::Value::as_str);
        let (Some(name), Some(version)) = (name, version) else {
            panic!("package-lock.json: {path} has no name or version");
        };
        let resolved = entry.get("resolved").and_then(serde_json::Value::as_str);
        out.insert((
            "npm",
            name.to_string(),
            version.to_string(),
            resolved.map(str::to_string),
        ));
    }
}

/// A pip requirements file in the hash-locked form: `name==version`, an optional `; marker`, and
/// indented `--hash` lines.
fn pypi(requirements: &str, out: &mut Parts) {
    let mut found = 0;
    for line in requirements.lines() {
        if line.trim().is_empty() || line.starts_with([' ', '#']) {
            continue;
        }
        let spec = line.split([';', '\\']).next().unwrap_or_default();
        let Some((name, version)) = spec.split_once("==") else {
            panic!("requirements.txt: not a pinned requirement: {line}");
        };
        found += 1;
        out.insert((
            "PyPI",
            name.trim().to_string(),
            version.trim().to_string(),
            Some("https://pypi.org/simple".to_string()),
        ));
    }
    assert!(found > 0, "requirements.txt pins no package");
}

/// The `[advisories] ignore` entries of `deny.toml`, in the file's order.
fn exceptions(deny: &str) -> Vec<serde_json::Value> {
    let deny: toml::Value = toml::from_str(deny).unwrap_or_else(|e| panic!("deny.toml: {e}"));
    let Some(ignore) = deny
        .get("advisories")
        .and_then(|a| a.get("ignore"))
        .and_then(toml::Value::as_array)
    else {
        return Vec::new();
    };
    ignore
        .iter()
        .map(|entry| {
            let id = entry.as_str().map_or_else(
                || text(entry.get("id"), "an ignore id in deny.toml"),
                str::to_string,
            );
            let reason = entry
                .get("reason")
                .and_then(toml::Value::as_str)
                .unwrap_or("No reason is given in deny.toml.");
            serde_json::json!({ "id": id, "reason": reason })
        })
        .collect()
}
