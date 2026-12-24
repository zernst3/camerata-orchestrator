#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A click-through needs Google Chrome, which only the UI checks have. The feature
//! `liveview-review` keeps it out of a plain `cargo test` and out of the test gate. A test binary
//! without an entry, or with an entry that lacks the feature, runs there and fails for want of
//! Chrome, as `clickthrough_crash_resume` once did.

use std::path::Path;

#[test]
fn every_click_through_binary_asks_for_the_browser_feature() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(crate_dir.join("Cargo.toml")).unwrap();
    let entries: Vec<&str> = manifest
        .split("\n[")
        .filter_map(|section| section.strip_prefix("[test]]"))
        .collect();
    let mut checked = 0;
    for file in std::fs::read_dir(crate_dir.join("tests")).unwrap() {
        let file = file.unwrap().file_name().into_string().unwrap();
        if !file.starts_with("clickthrough") || !file.ends_with(".rs") {
            continue;
        }
        let path = format!("path = \"tests/{file}\"");
        let entry = entries
            .iter()
            .find(|entry| entry.lines().any(|line| line == path))
            .unwrap_or_else(|| panic!("{file} has no [[test]] entry in crates/ui/Cargo.toml"));
        assert!(
            entry
                .lines()
                .any(|line| line == "required-features = [\"liveview-review\"]"),
            "the entry of {file} in crates/ui/Cargo.toml lacks required-features = \
             [\"liveview-review\"]"
        );
        checked += 1;
    }
    assert!(checked > 0, "no click-through binary was found");
}
