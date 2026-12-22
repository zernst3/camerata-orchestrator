#![allow(clippy::unwrap_used)]
//! Three small apps for the owner's ruling of 2026-12-22 (#1221) on apps without a layer for the
//! database: one calls its database from every route, one keeps to its repositories and one has
//! repositories and goes around them in one route (which forgets the soft-delete filter of the
//! repository). Only the last has a problem, at that one place. No configuration file, no model.

use std::path::Path;

use camerata_checks::arch_checker::{all_checkers, RepoView};

const LAYER_RULES: [&str; 2] = ["ARCH-STRICT-LAYERING-1", "ARCH-HANDLER-NO-DB-1"];

fn read(dir: &Path, root: &Path, files: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read(&path, root, files);
        } else {
            let name = path.strip_prefix(root).unwrap().display().to_string();
            files.push((name, std::fs::read_to_string(&path).unwrap()));
        }
    }
}

/// The places of `app` that a layer rule reports.
fn reported(app: &str) -> Vec<(String, usize)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/database_layer_apps")
        .join(app);
    let mut files = Vec::new();
    read(&root, &root, &mut files);
    assert!(files.len() >= 2, "{app}: the app must be read");
    let view = RepoView {
        spec: "acme/bookings",
        files: &files,
        highlight_budget: camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    all_checkers()
        .iter()
        .flat_map(|c| c.check(&view))
        .filter(|v| LAYER_RULES.contains(&&*v.rule_id))
        .map(|v| (v.file, v.line))
        .collect()
}

#[test]
fn an_app_that_calls_its_database_everywhere_is_silent() {
    assert_eq!(reported("no_layer"), vec![]);
}

#[test]
fn an_app_that_keeps_to_its_repositories_is_silent() {
    assert_eq!(reported("layer_kept"), vec![]);
}

#[test]
fn an_app_that_goes_around_its_repositories_is_reported_at_that_place() {
    assert_eq!(
        reported("layer_gone_around"),
        vec![("src/routes/export.ts".to_string(), 8)]
    );
}
