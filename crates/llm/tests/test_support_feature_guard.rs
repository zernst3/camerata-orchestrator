//! No production build can point the API client anywhere but the real API (#887).
//!
//! The test rig's dead API address (`camerata_llm::api_base::DeadApiGuard`, and the offline
//! switch a test build reads as that address) is compiled only under `cfg(test)` or the
//! `test-support` feature. That is a proof only while no product build turns the feature on. With
//! the workspace's resolver 2, a feature named in `[dev-dependencies]` reaches only test builds,
//! so this test holds every manifest and every build script to that:
//!
//! - a manifest names `test-support` only in a `[dev-dependencies]` table or as the crate's own
//!   `test-support = [...]` feature (which forwards it to the crates under it); never in
//!   `[dependencies]`, `[build-dependencies]` or another feature such as `default`;
//! - no script or workflow line that builds, installs or bundles a product passes
//!   `--all-features` or names `test-support`.
//!
//! The checks are pure functions over `(path, text)`, and the tests at the bottom plant each kind
//! of breach to prove they catch it.

use std::path::{Path, PathBuf};

const FEATURE: &str = "test-support";

/// Where a TOML comment starts (a manifest line here holds no `#` inside a string).
const TOML_COMMENT: char = '#';

/// Every way `manifest` (a Cargo.toml's text, at `path`) lets a product build have the feature.
fn manifest_breaches(path: &str, manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut section = String::new();
    for (n, raw) in manifest.lines().enumerate() {
        let line = raw.split(TOML_COMMENT).next().unwrap_or("").trim();
        if line.starts_with('[') {
            section = line.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        if !line.contains(FEATURE) {
            continue;
        }
        let dev = section == "dev-dependencies"
            || section.starts_with("dev-dependencies.")
            || section.ends_with(".dev-dependencies")
            || section.contains(".dev-dependencies.");
        let own_feature = section == "features" && line.starts_with(&format!("{FEATURE} ="));
        if !(dev || own_feature) {
            out.push(format!(
                "{path}:{}: `{FEATURE}` is turned on in [{section}], so a product build would \
                 have the test rig's seams: name it only in [dev-dependencies] (`{line}`)",
                n + 1
            ));
        }
    }
    out
}

/// Flags of a build line that turn the feature on in the binaries it builds: all features, or a
/// test, bench or all-target build (each builds the dev-dependencies, so their features reach the
/// binaries of the same invocation).
const FEATURE_FLAGS: &[&str] = &["--all-features", "--all-targets", "--tests", "--benches"];

/// Every line of `script` (at `path`) that builds a product with the feature, with all features or
/// together with its tests.
fn script_breaches(path: &str, script: &str) -> Vec<String> {
    script
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let builds = [
                "cargo build",
                "cargo install",
                "cargo bundle",
                "dx bundle",
                "dx build",
            ]
            .iter()
            .any(|verb| line.contains(verb));
            builds
                && (FEATURE_FLAGS.iter().any(|flag| line.contains(flag)) || line.contains(FEATURE))
        })
        .map(|(n, line)| {
            format!(
                "{path}:{}: a product build with `{FEATURE}`, all features or its tests would \
                 have the test rig's seams (`{}`)",
                n + 1,
                line.trim()
            )
        })
        .collect()
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the workspace root")
        .to_path_buf()
}

fn files_under(dir: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|n| n == "target" || n == ".git")
            {
                continue;
            }
            files_under(&path, keep, out);
        } else if keep(&path) {
            out.push(path);
        }
    }
}

fn read(root: &Path, path: &Path) -> (String, String) {
    let shown = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("could not read {shown} to check it: {e}"));
    (shown, text)
}

#[test]
fn no_manifest_turns_the_test_seams_on_for_a_product_build() {
    let root = workspace_root();
    let mut manifests = vec![root.join("Cargo.toml")];
    for dir in ["crates", "tools"] {
        files_under(
            &root.join(dir),
            &|p| p.file_name().is_some_and(|n| n == "Cargo.toml"),
            &mut manifests,
        );
    }
    assert!(
        manifests.len() > 10,
        "the check found only {} manifests; it cannot vouch for the workspace",
        manifests.len()
    );
    let llm = manifests
        .iter()
        .any(|p| p.ends_with("crates/llm/Cargo.toml"));
    assert!(llm, "the check did not find the API client's own manifest");
    let breaches: Vec<String> = manifests
        .iter()
        .flat_map(|p| {
            let (shown, text) = read(&root, p);
            manifest_breaches(&shown, &text)
        })
        .collect();
    assert!(breaches.is_empty(), "{}", breaches.join("\n"));
}

/// The whole proof leans on resolver 2 (or 3, which resolves features the same way): with it a
/// feature named in `[dev-dependencies]` reaches only the builds that build those dependencies.
/// Resolver 1 unifies them into every build, the product's included.
#[test]
fn the_workspace_keeps_dev_dependency_features_out_of_product_builds() {
    let root = workspace_root();
    let (shown, text) = read(&root, &root.join("Cargo.toml"));
    let resolver = text
        .lines()
        .map(|line| line.split(TOML_COMMENT).next().unwrap_or("").trim())
        .find_map(|line| line.strip_prefix("resolver"))
        .map(|rest| {
            rest.trim_start_matches([' ', '='])
                .trim_matches('"')
                .to_string()
        });
    assert!(
        matches!(resolver.as_deref(), Some("2" | "3")),
        "{shown} must set `resolver = \"2\"` (or \"3\"), found {resolver:?}: with resolver 1 a \
         dev-dependency's `{FEATURE}` reaches product builds"
    );
}

#[test]
fn no_build_script_builds_a_product_with_the_test_seams() {
    let root = workspace_root();
    let mut scripts = Vec::new();
    for dir in ["scripts", ".github"] {
        files_under(&root.join(dir), &|p| p.is_file(), &mut scripts);
    }
    assert!(
        !scripts.is_empty(),
        "the check found no build scripts; it cannot vouch for them"
    );
    let breaches: Vec<String> = scripts
        .iter()
        .filter_map(|p| {
            let shown = p
                .strip_prefix(&root)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned();
            // A binary file is not a script.
            std::fs::read_to_string(p)
                .ok()
                .map(|text| script_breaches(&shown, &text))
        })
        .flatten()
        .collect();
    assert!(breaches.is_empty(), "{}", breaches.join("\n"));
}

// ---- the checks catch what they exist to catch ----

#[test]
fn the_dev_dependency_and_the_forwarding_feature_pass() {
    let manifest = "[features]\n\
                    test-support = [\"camerata-llm/test-support\"]\n\
                    [dependencies]\n\
                    camerata-llm = { path = \"../llm\" }\n\
                    [dev-dependencies]\n\
                    camerata-llm = { path = \"../llm\", features = [\"test-support\"] }\n\
                    [target.'cfg(unix)'.dev-dependencies]\n\
                    camerata-llm = { path = \"../llm\", features = [\"test-support\"] }\n";
    assert_eq!(
        manifest_breaches("a/Cargo.toml", manifest),
        Vec::<String>::new()
    );
}

#[test]
fn the_feature_on_a_normal_dependency_is_caught() {
    let manifest = "[dependencies]\n\
                    camerata-llm = { path = \"../llm\", features = [\"test-support\"] }\n";
    let breaches = manifest_breaches("a/Cargo.toml", manifest);
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert!(breaches[0].contains("a/Cargo.toml:2"), "{}", breaches[0]);
    assert!(breaches[0].contains("[dependencies]"), "{}", breaches[0]);
}

#[test]
fn the_feature_in_default_or_a_build_dependency_or_a_table_is_caught() {
    for manifest in [
        "[features]\ndefault = [\"test-support\"]\n",
        "[features]\nall = [\n  \"test-support\",\n]\n",
        "[build-dependencies]\ncamerata-llm = { path = \"../llm\", features = [\"test-support\"] }\n",
        "[dependencies.camerata-llm]\npath = \"../llm\"\nfeatures = [\"test-support\"]\n",
        "[target.'cfg(unix)'.dependencies]\nx = { path = \"x\", features = [\"test-support\"] }\n",
    ] {
        assert_eq!(
            manifest_breaches("a/Cargo.toml", manifest).len(),
            1,
            "not caught: {manifest}"
        );
    }
}

#[test]
fn a_product_build_with_the_feature_or_all_features_is_caught() {
    for line in [
        "cargo build --release -p camerata --features test-support",
        "cargo build --release --all-features",
        "  dx bundle --release --features camerata-server/test-support",
        "cargo install --path crates/cli --all-features",
        "cargo build --release --all-targets -p camerata",
        "cargo build --tests -p camerata-server",
        "cargo build --benches",
    ] {
        assert_eq!(script_breaches("s.sh", line).len(), 1, "not caught: {line}");
    }
    for line in [
        "cargo build --release --locked -p camerata-server -p camerata-ui -p camerata",
        "cargo test -p camerata-ui --features visual-baselines --test visual",
        "cargo clippy --workspace --all-targets -- -D warnings",
    ] {
        assert!(
            script_breaches("s.sh", line).is_empty(),
            "wrongly caught: {line}"
        );
    }
}
