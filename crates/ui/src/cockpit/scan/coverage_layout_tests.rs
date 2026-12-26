//! The scan coverage list is a collapsed, scrolling, fixed-column container that says each
//! repeated note once with its repos (#1583), and the pre-start not-read files are one too.

use super::*;
use std::cell::RefCell;

thread_local! {
    static REPORT: RefCell<serde_json::Value> = const { RefCell::new(serde_json::Value::Null) };
}

fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(REPORT.with(|r| r.borrow().clone())).expect("the scan");
    rsx! { ScanResults { report } }
}

fn note(tool: &str, repo: Option<&str>, message: &str) -> serde_json::Value {
    serde_json::json!({ "tool": tool, "message": message, "repo": repo, "tool_failed": false })
}

/// 9 rules x 13 repos, plus two notes about the whole scan.
fn wall() -> (Vec<String>, Vec<serde_json::Value>) {
    let repos: Vec<String> = (0..13).map(|i| format!("acme/repo-{i:02}")).collect();
    let mut notes = Vec::new();
    for rule in 0..9 {
        for repo in &repos {
            notes.push(note(
                "unrouted",
                Some(repo),
                &format!("Could not preview RULE-{rule}-1, no scan-runnable tool wired."),
            ));
        }
    }
    notes.push(note(
        "runtime-eol",
        None,
        "Not checked: Node.js declared as a range.",
    ));
    notes.push(note(
        "runtime-vulnerabilities",
        None,
        "Not checked: no patch release.",
    ));
    (repos, notes)
}

fn render(repos: &[String], notes: Vec<serde_json::Value>) -> String {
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

#[test]
fn the_coverage_list_is_one_collapsed_container_with_the_full_note_count() {
    let (repos, notes) = wall();
    let html = render(&repos, notes);
    // 9 x 13 + 2 = 119 notes: the header counts every one.
    assert!(
        html.contains(r#"<details class="scan-coverage-notes""#),
        "a details container, closed by default:\n{html}"
    );
    assert!(!html.contains("scan-coverage-notes\" open"), "{html}");
    assert!(
        html.contains(r#"<span class="scan-coverage-count">119</span>"#),
        "{html}"
    );
    assert!(html.contains(r#"class="scan-coverage-grid""#), "{html}");
}

#[test]
fn nine_rules_on_thirteen_repos_are_nine_group_lines_saying_13_repos() {
    let (repos, notes) = wall();
    let html = render(&repos, notes);
    assert_eq!(
        html.matches(r#"class="scan-coverage-group""#).count(),
        9,
        "{html}"
    );
    assert_eq!(html.matches("13 repos").count(), 9, "{html}");
    // Every repo stays reachable under each group.
    assert_eq!(
        html.matches(r#"<li title="acme/repo-07">"#).count(),
        9,
        "{html}"
    );
    // The notes about the whole scan keep their own plain rows.
    assert!(html.contains("Node.js declared as a range."), "{html}");
    assert!(html.contains("no patch release."), "{html}");
}

#[test]
fn the_grid_has_fixed_columns_and_the_container_scrolls() {
    let css = crate::style::GLOBAL_CSS;
    // The rule line that names `sel` (alone or in a list) and its declarations.
    let rule = |sel: &str| -> String {
        css.lines()
            .find(|l| l.contains(&format!("{sel} {{")) || l.contains(&format!("{sel}, ")))
            .unwrap_or_else(|| panic!("no rule {sel}"))
            .to_string()
    };
    assert!(rule(".scan-coverage-grid").contains("max-height"));
    assert!(rule(".scan-coverage-grid").contains("overflow-y: auto"));
    assert!(rule(".scan-coverage-note").contains("grid-template-columns: 110px 230px"));
    assert!(rule(".scan-coverage-group-head").contains("grid-template-columns: 110px 230px"));
    assert!(rule(".not-read-rows-body").contains("overflow-y: auto"));
}

fn not_read_notice() -> Element {
    let block = camerata_ui_core::readiness::OverLimitBlock {
        not_read_rows: (0..40)
            .map(|i| camerata_ui_core::readiness::NotReadRow {
                line: format!("acme/repo-{i:02}, File type not recognized (.zzz, 2 files)"),
                paths: vec![format!("repo-{i:02}/a.zzz"), format!("repo-{i:02}/b.zzz")],
            })
            .collect(),
        ..Default::default()
    };
    rsx! { crate::source_ui::OverLimitNotice { block } }
}

#[test]
fn the_not_read_files_are_a_closed_scrolling_container_with_a_count() {
    let mut vdom = VirtualDom::new(not_read_notice);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains(r#"<details class="not-read-groups""#),
        "{html}"
    );
    assert!(!html.contains("not-read-groups\" open"), "{html}");
    assert!(
        html.contains(r#"<span class="not-read-count">80</span>"#),
        "forty rows of two files are eighty files: {html}"
    );
    assert!(html.contains(r#"class="not-read-rows-body""#), "{html}");
    // Every row line is still there, whole, with the whole line as its tooltip.
    assert!(
        html.contains("acme/repo-39, File type not recognized (.zzz, 2 files)"),
        "{html}"
    );
    assert!(html.contains(r#"title="acme/repo-39, File type"#), "{html}");
}
