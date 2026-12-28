//! #1133: every major problem (one rated critical or high) is decided before export. The seed is
//! the clean project with the decision on one high revoked through the server's own route, so a
//! single high is undecided: the export panel is blocked, the gate holds that high as "high, no
//! decision" and Review names it. The reviewer confirms it there, then the export goes through and
//! the package's workbook says "major".

use serde_json::{json, Value};

use super::support::{self, Seed, SeededProject, Stack};
use super::{export_zip, workbook_text, Model};

/// The high the seed leaves undecided: sql-04, a high the clean variant confirms on the row.
const HIGH_SITE: &str = "sql-04";

#[allow(non_upper_case_globals)]
impl Seed {
    /// The clean project with the reviewer's decision on one high (sql-04) revoked.
    pub const CleanButOneHigh: Seed = Seed::variant("clean").then(revoke_the_high);
}

/// The site key of the row at `place` (`path`, `line`) in the latest inspection.
pub(super) fn site_key(api: &str, path: &str, line: u64) -> String {
    let report = support::get_json(&format!("{api}/reviewed-report"));
    report["findings"]
        .as_array()
        .expect("the reviewed report's rows")
        .iter()
        .find(|f| f["path"] == path && f["line"] == line)
        .and_then(|f| f["site_key"].as_str())
        .unwrap_or_else(|| panic!("no row at {path}:{line}"))
        .to_string()
}

/// The seed's setup: revoke the live decision the reviewer made on the high, through the route
/// the review screens use.
fn revoke_the_high(project: &SeededProject) {
    let model = Model::load();
    let site = model.site(HIGH_SITE);
    assert_eq!(site["severity"], "high", "{site}");
    let key = site_key(
        project.api,
        site["path"].as_str().expect("a path"),
        site["line"].as_u64().expect("a line"),
    );
    let decisions = support::get_json(&format!("{}/decisions", project.api));
    let live: Vec<&Value> = decisions["decisions"]
        .as_array()
        .expect("the decision records")
        .iter()
        .filter(|d| d["key"] == key.as_str() && d["revoked_at"].is_null())
        .collect();
    assert_eq!(
        live.len(),
        1,
        "the clean seed decides the high once: {live:?}"
    );
    let id = live[0]["id"].as_str().expect("a decision id");
    project.post(
        &format!("/api/projects/{}/decisions/{id}/revoke", project.project),
        &json!({}),
    );
}

#[test]
fn an_undecided_high_blocks_the_export_until_it_is_decided() {
    let model = Model::load();
    let site = model.site(HIGH_SITE);
    let place = format!("{}:{}", site["path"].as_str().unwrap(), site["line"]);
    let stack = Stack::open(Seed::CleanButOneHigh);

    // The export is blocked, and the gate holds exactly the high, for being a high with no
    // decision.
    stack.wait_for("the gate's refusal", "T.count('.export-blocked') === 1");
    let held = stack.gate_held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["reason"], "high_without_decision", "{held:?}");
    assert_eq!(
        format!("{}:{}", held[0]["path"].as_str().unwrap(), held[0]["line"]),
        place,
        "{held:?}"
    );
    let panel = stack.text(".export-blocked-head");
    assert_eq!(
        panel, "Export blocked: 1 held row needs a decision (it is in Review).",
        "{panel}"
    );
    assert_eq!(
        stack.js("T.count('.export-clear .btn-run')"),
        0,
        "the Export button is gone"
    );
    let mut blocked = model.clean_strip();
    blocked.confirmed -= 1;
    blocked.unresolved += 1;
    blocked.held = 1;
    stack.assert_shell_counts(&blocked);

    // The panel's door: Review shows the high, at its place, held for being a high.
    stack.click(".export-blocked .export-open-review", "Open Review");
    stack.wait_for(
        "the held high in Review",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
    let detail = stack.text(".site-detail");
    assert!(
        detail.contains("Held from export: high, no decision. Decide it to release."),
        "{detail}"
    );

    // Decide it: confirm the row itself. The hold falls and the Export button is back.
    stack.wait_for(
        "the decision buttons",
        "T.count('.site-detail-actions .pane-dispose') > 0",
    );
    stack.look_at_the_next_row();
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for(
        "the Export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    assert!(stack.gate_held().is_empty(), "{:?}", stack.gate_held());
    stack.assert_shell_counts(&model.clean_strip());

    // Export: the package ships, and its workbook says every major problem was decided.
    let zip_bytes = export_zip(&stack);
    let text = workbook_text(&zip_bytes);
    assert!(
        text.contains("Every place with a major problem and every place the review marked unsure"),
        "the workbook's review sentence says major"
    );
    assert!(
        text.contains("Major problem"),
        "the workbook's glossary carries the term"
    );
    stack.assert_no_model_calls();
}
