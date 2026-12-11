//! The operator's scan results panel names the repository on each coverage note (#894).
//!
//! The panel printed only the note's tool and message, so on a scan of several repositories the
//! operator read that a tool did not run with no repository named. Each note now shows the
//! repository it carries. The notes here are the server's own `CoverageNote` values, serialized
//! as the scan sends them, so the test also proves the wire keeps the repository; the screen is
//! the real `ScanResults`.

use super::*;
use std::cell::RefCell;

thread_local! {
    static REPORT: RefCell<serde_json::Value> = const { RefCell::new(serde_json::Value::Null) };
}

/// A coverage note as the server stores and sends it.
fn server_note(tool: &str, repo: Option<&str>, message: &str) -> serde_json::Value {
    serde_json::to_value(camerata_server::onboard::CoverageNote {
        tool: tool.to_string(),
        message: message.to_string(),
        repo: repo.map(str::to_string),
        tool_failed: false,
    })
    .expect("a note serializes")
}

fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(REPORT.with(|r| r.borrow().clone())).expect("the scan");
    rsx! { ScanResults { report } }
}

/// The results screen's HTML for a scan of `repos` that left `notes`.
fn screen_for(repos: &[&str], notes: Vec<serde_json::Value>) -> String {
    REPORT.with(|r| {
        *r.borrow_mut() = serde_json::json!({
            "repos": repos, "files_scanned": 4, "findings": [], "proposed_rules": [],
            "gated": false, "coverage_notes": notes,
        })
    });
    let mut vdom = VirtualDom::new(screen);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

/// The text of `html` with its tags removed and its spaces collapsed.
fn text_of(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Each coverage note row of the panel, in order: its HTML.
fn note_rows(html: &str) -> Vec<String> {
    html.split(r#"<div class="scan-coverage-note">"#)
        .skip(1)
        .map(|row| row.split("</div>").next().unwrap_or("").to_string())
        .collect()
}

/// The repository a row names, from its own element, or `None`.
fn row_repo(row: &str) -> Option<String> {
    let at = row.find(r#"class="scan-coverage-note-repo""#)?;
    let rest = &row[at..];
    let open = rest.find('>')? + 1;
    let close = rest.find("</span>")?;
    Some(rest[open..close].trim().to_string())
}

/// The red case of #894: a scan of two repositories, each note names the repository it is about.
#[test]
fn on_a_two_repo_scan_each_note_names_its_repo() {
    let html = screen_for(
        &["acme/portal", "acme/api"],
        vec![
            server_note(
                "osv-scanner",
                Some("acme/api"),
                "dependency audit (osv-scanner) did not run on this repo",
            ),
            server_note(
                "osv-scanner",
                Some("acme/portal"),
                "Dependency manifests not audited (no lockfile): web/package.json.",
            ),
        ],
    );
    let rows = note_rows(&html);
    assert_eq!(rows.len(), 2, "two note rows:\n{html}");
    assert_eq!(
        row_repo(&rows[0]).as_deref(),
        Some("acme/api"),
        "{}",
        rows[0]
    );
    assert!(
        text_of(&rows[0]).contains("did not run on this repo"),
        "{}",
        rows[0]
    );
    assert_eq!(
        row_repo(&rows[1]).as_deref(),
        Some("acme/portal"),
        "{}",
        rows[1]
    );
    assert!(
        text_of(&rows[1]).contains("web/package.json"),
        "{}",
        rows[1]
    );
    // The repository sits between the tool and the message, so the row reads in that order.
    let row = text_of(&rows[0]);
    let (tool, repo, message) = (
        row.find("osv-scanner").expect("tool"),
        row.find("acme/api").expect("repo"),
        row.find("dependency audit").expect("message"),
    );
    assert!(tool < repo && repo < message, "{row}");
}

/// A one-repo scan names its repository too: the operator reads the same row shape every time.
#[test]
fn on_a_one_repo_scan_the_note_names_its_repo_too() {
    let html = screen_for(
        &["acme/portal"],
        vec![server_note(
            "semgrep",
            Some("acme/portal"),
            "semgrep did not run: no rules for this stack",
        )],
    );
    let rows = note_rows(&html);
    assert_eq!(rows.len(), 1, "{html}");
    assert_eq!(
        row_repo(&rows[0]).as_deref(),
        Some("acme/portal"),
        "{}",
        rows[0]
    );
}

/// A note about the whole scan (or one stored before notes carried their repository) names no
/// repository: the panel never guesses one.
#[test]
fn a_note_with_no_repo_names_none() {
    let html = screen_for(
        &["acme/portal", "acme/api"],
        vec![
            server_note("unrouted", None, "2 rules had no check to run them."),
            server_note("eslint", Some("  "), "eslint did not run: no config"),
        ],
    );
    let rows = note_rows(&html);
    assert_eq!(rows.len(), 2, "{html}");
    for row in &rows {
        assert_eq!(row_repo(row), None, "{row}");
    }
}
