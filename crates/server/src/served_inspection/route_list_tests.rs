//! The route-list test (#790): a review, decision or export route that reads the latest
//! inspection without taking an id fails here.
//!
//! Two halves. This file reads every route path the server's source registers and fails on one
//! whose path reads like review, decision or export work and that is in neither
//! [`INSPECTION_ROUTES`] nor [`NOT_AN_INSPECTION`]. `route_tests.rs` then calls every listed route
//! with an id the project does not have: a route that reads the latest without taking an id
//! answers with the latest instead of the refusal, and fails.

use std::path::{Path, PathBuf};

use super::{INSPECTION_ROUTES, NOT_AN_INSPECTION};

const PREFIX: &str = "/api/projects/:id/";

/// Words that make a project route review, decision or export work.
const WORDS: &[&str] = &[
    "review",
    "decision",
    "standard",
    "edit",
    "finding",
    "merge",
    "report",
    "export",
    "triage",
    "escalation",
    "sample",
    "advisory",
    "checks",
];

/// Every `.rs` file under `dir` that is not a test file.
fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_dir() {
            if name != "tests" {
                source_files(&path, out);
            }
        } else if name.ends_with(".rs") && !name.contains("test") {
            out.push(path);
        }
    }
}

/// Every project route path registered in the server's source. The triage log's path is built
/// with `concat!` from the package's file name, so a bare prefix followed by that macro reads as
/// the triage log; any other bare prefix fails, so a new `concat!` route is never skipped.
fn registered_paths() -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    source_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut out = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let mut rest = *line;
            while let Some(at) = rest.find(&format!("\"{PREFIX}")) {
                let tail = &rest[at + 1..];
                let end = tail.find('"').unwrap_or(tail.len());
                let path = &tail[..end];
                if path == PREFIX {
                    let next = lines[i..lines.len().min(i + 4)].join(" ");
                    assert!(
                        next.contains("pkg_triage_log_file!()"),
                        "{}:{}: a route path built with concat! that this test cannot read",
                        file.display(),
                        i + 1
                    );
                    out.push((format!("{PREFIX}triage-log.csv"), file.clone()));
                } else {
                    out.push((path.to_string(), file.clone()));
                }
                rest = &tail[end..];
            }
        }
    }
    out
}

/// A path is review work when one of its words starts with one of [`WORDS`] ("reviewed" is,
/// "preview" is not).
fn is_review_work(path: &str) -> bool {
    let tail = path.strip_prefix(PREFIX).unwrap_or(path);
    tail.split(['/', '-', '.'])
        .any(|word| WORDS.iter().any(|w| word.starts_with(w)))
}

#[test]
fn every_review_decision_and_export_route_takes_an_inspection_id_or_says_why_not() {
    let registered = registered_paths();
    assert!(
        registered
            .iter()
            .any(|(p, _)| p == "/api/projects/:id/review"),
        "the scan found no review route: it is reading the wrong files"
    );
    let mut missing = Vec::new();
    for (path, file) in &registered {
        if !is_review_work(path) {
            continue;
        }
        let listed = INSPECTION_ROUTES.iter().any(|r| r.path == path)
            || NOT_AN_INSPECTION.iter().any(|(p, _)| p == path);
        if !listed {
            missing.push(format!("{path} ({})", file.display()));
        }
    }
    assert!(
        missing.is_empty(),
        "review, decision or export routes that are in neither INSPECTION_ROUTES nor \
         NOT_AN_INSPECTION (served_inspection.rs). Make each take the `inspection` id, or say \
         why it serves no inspection:\n{}",
        missing.join("\n")
    );
}

#[test]
fn every_listed_route_is_registered() {
    let registered = registered_paths();
    for path in INSPECTION_ROUTES
        .iter()
        .map(|r| r.path)
        .chain(NOT_AN_INSPECTION.iter().map(|(p, _)| *p))
    {
        assert!(
            registered.iter().any(|(p, _)| p == path),
            "{path} is listed but the server registers no such route"
        );
    }
}

#[test]
fn a_new_route_of_review_work_is_caught() {
    // The scan's own filter, on paths a later story might add.
    assert!(is_review_work("/api/projects/:id/review/new-lane"));
    assert!(is_review_work("/api/projects/:id/summary-export"));
    assert!(is_review_work("/api/projects/:id/rewrite-advisory"));
    assert!(is_review_work(
        "/api/projects/:id/decisions/:decision_id/undo"
    ));
    assert!(!is_review_work("/api/projects/:id/git/status"));
    assert!(!is_review_work("/api/projects/:id/delete-all-preview"));
}
