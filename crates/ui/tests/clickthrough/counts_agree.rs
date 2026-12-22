//! #1716, clicked through: the Queue and Review name one number of undecided findings. The rules that
//! were not assessed are named beside it as rows that need no decision, a decision made in either
//! screen moves both counts, and once the Queue is empty Review says that nothing is left.

use std::path::Path;

use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::ScanReport;
use camerata_server::AppState;
use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{Seed, Stack};
use super::token;

const PROJECT: &str = "Acme Portal";
const STRIP: &str = ".progress-strip .progress-counts";

/// Two problems and three rules that could not be assessed.
fn report(repo: &str) -> ScanReport {
    let problem = |path: &str, line: usize| {
        json!({
            "repo": repo, "path": path, "line": line, "rule_id": "ARCH-SYNTH-RULE-1",
            "severity": "medium", "snippet": format!("call_{line}()"),
            "detail": "The handler skips the agreed shape.", "category": "arch-conformance",
            "status": "active", "kind": "deviation", "deviating_sites": 2,
            "assessed_sites": 9, "convention_label": "The agreed shape",
        })
    };
    let not_assessed = |n: usize| {
        json!({
            "repo": repo, "path": "", "line": 0, "rule_id": format!("ARCH-SYNTH-TOOL-{n}"),
            "severity": "info", "snippet": "", "detail": "The tool did not start.",
            "status": "active", "kind": "not_assessed", "reason": "tool_failed",
            "reason_detail": "the tool did not start",
        })
    };
    let findings: Vec<Value> = [problem("src/a.rs", 3), problem("src/b.rs", 9)]
        .into_iter()
        .chain((1..=3).map(not_assessed))
        .collect();
    let mut report = ScanReport::gated(&[repo.to_string()]);
    report.gated = false;
    report.files_scanned = 40;
    report.code_lines = 4_000;
    report.findings = findings
        .into_iter()
        .map(|f| serde_json::from_value(f).expect("a finding"))
        .collect();
    report.provenance.started_at = "2026-12-01T09:00:00Z".to_string();
    report.provenance.finished_at = "2026-12-01T10:00:00Z".to_string();
    report
}

/// That inspection as the seeded project's latest, written through the server's own stores: the
/// project's repository is linked to a clone, so it opens like any other.
fn save_the_inspection(data_dir: &Path) {
    let state = AppState::from_data_dir(&data_dir.join("camerata"));
    let projects = state.projects().list();
    let project = projects
        .iter()
        .find(|p| p.name == PROJECT)
        .expect("the seeded project");
    let seeded = state
        .inspections()
        .latest(&project.id)
        .expect("the seeded inspection");
    let mut entry = InspectionEntry::from_report(
        &project.id,
        report(&seeded.report.repos[0]),
        InspectionKind::Full,
    );
    entry.rule_digest = seeded.rule_digest;
    assert_eq!(entry.report.findings.len(), 5, "no row was merged");
    let saved = state.inspections().append(entry).expect("the inspection");
    let latest = state.inspections().latest(&project.id).expect("a latest");
    assert_eq!(latest.id, saved.id, "it is the one the project opens");
}

fn open_the_queue() -> Stack {
    let stack = Stack::open_app_with(Seed::Base, save_the_inspection);
    stack.wait_text(".pg-card-name", PROJECT);
    stack.open_project(PROJECT, &INSPECTION);
    stack.wait_for(
        "the Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    stack.click(".kind-tab", "Queue");
    stack.wait_for("the rule's header", "T.count('.queue-hdr') > 0");
    stack
}

/// The strip of the screen that is showing reads `Undecided left of 2`, and names the three rows.
fn strip_says(stack: &Stack, left: usize) {
    stack.wait_text(STRIP, &format!("Undecided {left} of 2 "));
    stack.wait_text(STRIP, "3 rows need no decision");
}

#[test]
fn the_queue_and_review_count_the_same_and_both_end_at_nothing_left() {
    let stack = open_the_queue();
    strip_says(&stack, 2);
    stack.click(".kind-tab", "Review");
    stack.wait_for("Review's strip", "T.count('.review-strip') > 0");
    strip_says(&stack, 2);
    stack.wait_text(".triage-tab", "2 undecided");

    stack.click(".kind-tab", "Queue");
    stack.click(".deviation-bulk-confirm", "Confirm all 2");
    strip_says(&stack, 0);
    stack.click(".kind-tab", "Review");
    stack.wait_text(".review-strip", "Nothing is left to decide");
    strip_says(&stack, 0);
    stack.wait_text(".triage-tab", "0 undecided");
    stack.assert_no_model_calls();
}

/// A decision made in Review is on the Queue when the reviewer goes back to it.
#[test]
fn the_queue_follows_a_decision_made_in_review() {
    let stack = open_the_queue();
    strip_says(&stack, 2);
    stack.click(".kind-tab", "Review");
    stack.wait_for("the tree", "T.count('.tree-node') > 0");
    let tree = super::support::get_json(&format!("{}/review/tree", stack.api));
    let rule = tree["nodes"]
        .as_array()
        .expect("the tree's nodes")
        .iter()
        .find(|n| n["level"] == "rule" && n["counts"]["sites"] == 2)
        .expect("the rule with two places");
    let (category, rule) = (&rule["parent"], &rule["id"]);
    let node = |id: &Value| token(id.as_str().expect("a node id"));
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-chevron", node(category)),
        "",
    );
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-label", node(rule)),
        "",
    );
    stack.click(".tree-right .pane-dispose", "Confirm all");
    stack.type_into(".queue-reason-input", "", "agreed with the team");
    stack.click(".queue-prompt-commit", "");
    stack.wait_text(".review-strip", "Nothing is left to decide");
    stack.click(".kind-tab", "Queue");
    strip_says(&stack, 0);
    stack.assert_no_model_calls();
}
