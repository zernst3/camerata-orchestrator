//! The checks in code over the apps of `crates/rules/tests/fixtures/rule_pairs` (#1707): an app
//! that has to stay silent for a rule is silent for that rule's check, and code after a fix is
//! silent for every check. What a check has to report is held by its own tests.

use std::path::{Path, PathBuf};

use camerata_checks::arch_checker::{all_checkers, RepoView};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../rules/tests/fixtures/rule_pairs")
}

fn read_app(root: &Path, at: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(at).unwrap_or_else(|e| panic!("{}: {e}", at.display())) {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            read_app(root, &path, out);
        } else {
            let name = path
                .strip_prefix(root)
                .expect("a file of the app")
                .to_string_lossy();
            let text = std::fs::read_to_string(&path).expect("a text file");
            out.push((name.replace('\\', "/"), text));
        }
    }
}

#[test]
fn correct_code_is_silent_in_every_check_that_must_be_silent() {
    let mut wrong = Vec::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(root())
        .expect("the folder of pairs")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    for dir in entries {
        let key = std::fs::read_to_string(dir.join("case.toml")).expect("a key");
        let key: toml::Value = toml::from_str(&key).expect("a readable key");
        for app in key["app"].as_array().expect("apps") {
            let folder = app["folder"].as_str().expect("a folder");
            let all_rules = app.get("all_rules").and_then(|v| v.as_bool()) == Some(true);
            let silent_for: Vec<&str> = app
                .get("silent_for")
                .and_then(|v| v.as_array())
                .map(|v| v.iter().filter_map(|r| r.as_str()).collect())
                .unwrap_or_default();
            let mut files = Vec::new();
            read_app(&dir.join(folder), &dir.join(folder), &mut files);
            files.sort();
            let view = RepoView {
                spec: "acme/app",
                files: &files,
            };
            for v in all_checkers().iter().flat_map(|c| c.check(&view)) {
                if all_rules || silent_for.contains(&v.rule_id.as_str()) {
                    wrong.push(format!(
                        "{}/{folder}/{}:{} {}: {}",
                        dir.display(),
                        v.file,
                        v.line,
                        v.rule_id,
                        v.message
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
