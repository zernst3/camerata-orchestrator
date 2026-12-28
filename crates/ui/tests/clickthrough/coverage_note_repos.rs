//! #894: the scan results panel names the repository on each coverage note. The seed is the base
//! project with a saved inspection draft whose scan covered two repositories and left a note on
//! each, saved through the server's own draft route. Opening the project asks whether to continue
//! the saved inspection; "Continue where you left off" brings the scan back and the panel shows
//! each note with its repository.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{Seed, SeededProject, Stack};

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project with a saved scan of `acme/portal` and `acme/api` that left one coverage
    /// note on each repository and one about the whole scan.
    pub const WithTwoRepoScanNotes: Seed = Seed::variant("base").then(save_two_repo_scan);
}

/// The seed's setup: the project is the open one and its draft holds the two-repo scan, each note
/// in the server's own `CoverageNote` shape.
fn save_two_repo_scan(project: &SeededProject) {
    project.post("/api/projects/active", &json!({ "id": project.project }));
    let note = |tool: &str, repo: Option<&str>, message: &str| {
        serde_json::to_value(camerata_server::onboard::CoverageNote {
            tool: tool.to_string(),
            message: message.to_string(),
            repo: repo.map(str::to_string),
            tool_failed: false,
        })
        .expect("a note serializes")
    };
    project.post(
        &project.draft_path(),
        &json!({
            "scan": {
                "repos": ["acme/portal", "acme/api"],
                "files_scanned": 4,
                "findings": [],
                "proposed_rules": [],
                "gated": false,
                "coverage_notes": [
                    note(
                        "osv-scanner",
                        Some("acme/api"),
                        "dependency audit (osv-scanner) did not run on this repo",
                    ),
                    note(
                        "osv-scanner",
                        Some("acme/portal"),
                        "Dependency manifests not audited (no lockfile): web/package.json.",
                    ),
                    note("unrouted", None, "2 rules had no check to run them."),
                ],
            }
        }),
    );
}

#[test]
fn the_scan_results_panel_names_the_repo_on_each_coverage_note() {
    let stack = Stack::open_app(Seed::WithTwoRepoScanNotes);

    // Opening the project finds the saved inspection and asks; continuing brings the scan back.
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.open_screen_meanwhile(&INSPECTION);
    stack.settle(before, INSPECTION.boot_reads);

    // The saved scan comes back and its coverage panel lists the three notes.
    stack.wait_text(".scan-coverage-notes-title", "Scan coverage");
    let rows = stack.js_string(
        "T.all('.scan-coverage-note').map(r => { \
           const repo = r.querySelector('.scan-coverage-note-repo'); \
           const msg = r.querySelector('.scan-coverage-note-msg'); \
           return (repo ? repo.textContent.trim() : '-') + ' | ' + msg.textContent.trim(); \
         }).join('\\n')",
    );
    let rows: Vec<&str> = rows.lines().collect();
    assert_eq!(rows.len(), 3, "three note rows:\n{}", stack.page_text());
    assert!(
        rows[0].starts_with("acme/api | ") && rows[0].contains("did not run on this repo"),
        "the failed audit names acme/api: {rows:?}"
    );
    assert!(
        rows[1].starts_with("acme/portal | ") && rows[1].contains("web/package.json"),
        "the manifests note names acme/portal: {rows:?}"
    );
    assert!(
        rows[2].starts_with("- | "),
        "a note about the whole scan names no repository: {rows:?}"
    );
    stack.assert_no_model_calls();
}
