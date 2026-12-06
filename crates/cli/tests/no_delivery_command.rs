#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The command line has no way to send code to a repository (#785).
//!
//! On a client engagement every push, ship and pull request route of the server refuses with the
//! owner's sentence (`camerata_server::client_delivery::NOTICE`). The command line is a thin client
//! of those routes (`camerata_client`) and has no command that calls one, so there is no command
//! line path to refuse. This test keeps it that way: a command or client call that reaches a
//! delivery route fails here until it prints the server's refusal sentence and exits non-zero, with
//! its own test.

use std::path::Path;

/// The paths of the routes that can send code to a repository
/// (`camerata_server::client_delivery::GUARDED_ROUTES`).
const DELIVERY_PATH_PIECES: &[&str] = &[
    "/ship",
    "/git/push",
    "/pr/open",
    "/intake/ship",
    "/onboard/apply",
    "/onboard/open-pr",
    "/onboard/arm",
    "/onboard/ignore",
    "/emit",
];

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((
                path.display().to_string(),
                std::fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[test]
fn no_command_line_or_client_code_calls_a_delivery_route() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&manifest.join("src"), &mut files);
    sources(&manifest.join("../client/src"), &mut files);
    sources(&manifest.join("../mcp/src"), &mut files);
    assert!(!files.is_empty());
    for (path, text) in files {
        // Only the code before a file's test module counts.
        let live = text.split("#[cfg(test)]").next().unwrap_or("");
        for piece in DELIVERY_PATH_PIECES {
            // A route path is quoted in the source: `"/api/projects/{id}/ship"`, `"/ship"` and so on.
            let hit = live
                .lines()
                .filter(|l| l.contains("/api/"))
                .any(|l| l.contains(&format!("{piece}\"")) || l.contains(&format!("{piece}?")));
            assert!(
                !hit,
                "{path} calls a delivery route ({piece}): it must print the server's refusal \
                 sentence and exit non-zero on a client engagement, with a test"
            );
        }
    }
}
