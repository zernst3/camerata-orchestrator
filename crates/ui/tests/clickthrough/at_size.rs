//! The review of a large saved inspection: 8,500 findings in 13 made-up repositories, 3,000 of them
//! decided already. Opening the project draws the Queue, and the group decisions come on once the
//! decision store and the release gate have answered. The times are printed, not asserted (a shared
//! runner says nothing about an operator's machine): `scripts/clickthrough.sh at_size -- --nocapture`
//! shows them. What is asserted is what the operator needs: every finding is there, the stored
//! decisions are kept and Confirm all can be pressed.

use std::path::Path;
use std::time::Instant;

use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};
use camerata_server::decisions::DecisionCtx;
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::ScanReport;
use camerata_server::AppState;
use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{get_json, Seed, Stack};

const FINDINGS: usize = 8_500;
const REPOS: usize = 13;
const RULES: usize = 40;
const DECIDED: usize = 3_000;
const PROJECT: &str = "Acme At Size";

fn repo(n: usize) -> String {
    format!("acme/svc{n}")
}

/// Medium rows only: a group decision leaves a major row for a decision of its own (#1133).
fn report() -> ScanReport {
    let findings = (0..FINDINGS)
        .map(|i| {
            json!({
                "repo": repo(i % REPOS),
                "path": format!("src/mod{}/file{}.rs", (i / 20) % 40, i / 20),
                "line": 1 + (i % 20) * 7,
                "rule_id": format!("ARCH-SYNTH-RULE-{}-1", i % RULES),
                "severity": "medium",
                "snippet": format!("call_{i}(arg_{})", i % 97),
                "detail": format!("synthetic finding number {i} about handler {}", i % 211),
                "category": "arch-conformance",
                "status": "active", "kind": "deviation", "deviating_sites": 212,
                "assessed_sites": 900, "convention_label": "The agreed shape",
            })
        })
        .map(|f| serde_json::from_value(f).expect("a finding"))
        .collect();
    let mut report = ScanReport::gated(&(0..REPOS).map(repo).collect::<Vec<_>>());
    report.gated = false;
    report.files_scanned = 4_000;
    report.code_lines = 400_000;
    report.findings = findings;
    report.provenance.started_at = "2026-12-01T09:00:00Z".to_string();
    report.provenance.finished_at = "2026-12-01T10:00:00Z".to_string();
    report
}

/// A second project whose store holds the large inspection and the decisions, written through the
/// server's own stores before the server starts.
fn save_the_large_inspection(data_dir: &Path) {
    let state = AppState::from_data_dir(&data_dir.join("camerata"));
    let project = state
        .projects()
        .create(PROJECT, (0..REPOS).map(repo).collect())
        .expect("the project");
    // The project opens once each repository is linked to a clone of it.
    for n in 0..REPOS {
        let clone = data_dir.join("clones").join(format!("acme-svc{n}"));
        std::fs::create_dir_all(&clone).expect("a clone folder");
        let origin = format!("https://github.com/{}.git", repo(n));
        for args in [
            &["init", "-q"][..],
            &["remote", "add", "origin", origin.as_str()][..],
        ] {
            let done = std::process::Command::new("git")
                .args(args)
                .current_dir(&clone)
                .status()
                .expect("git runs");
            assert!(done.success(), "git {args:?}");
        }
        state
            .settings()
            .set_repo_path(&repo(n), Some(clone.to_string_lossy().into_owned()));
    }
    // Kept with the rules the seed's own inspection ran with.
    let seeded = state.projects().list();
    let rule_digest = seeded
        .iter()
        .find_map(|p| state.inspections().latest(&p.id))
        .and_then(|e| e.rule_digest);
    assert!(rule_digest.is_some(), "the seed keeps its rules");
    let mut entry = InspectionEntry::from_report(&project.id, report(), InspectionKind::Full);
    entry.rule_digest = rule_digest;
    assert_eq!(entry.report.findings.len(), FINDINGS, "no row was merged");
    let keys: Vec<String> = entry
        .report
        .findings
        .iter()
        .take(DECIDED)
        .map(|f| f.site_key.clone())
        .collect();
    let entry = state.inspections().append(entry).expect("the inspection");
    let node = "rule:ARCH-SYNTH-RULE-0-1";
    let req: NewDecisionReq = serde_json::from_value(json!({
        "scope": Scope::Node(node.to_string()),
        "state": DecisionState::Confirmed,
        "reason": "Agreed with the team.",
    }))
    .expect("a decision");
    state
        .decisions()
        .record_node(
            &project.id,
            node,
            &keys,
            &req,
            DecisionCtx {
                run_id: &entry.id,
                engine_version: "test",
                now: "2026-12-02T09:00:00Z",
            },
        )
        .expect("the decisions are stored");
}

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = work();
    println!("at size: {what}: {:.2} s", started.elapsed().as_secs_f64());
    out
}

#[test]
fn a_large_saved_inspection_opens_on_a_queue_whose_group_decisions_work() {
    let stack = Stack::open_app_with(Seed::Base, save_the_large_inspection);
    stack.wait_text(".pg-card-name", PROJECT);
    let origin = format!("http://127.0.0.1:{}", stack.app_server().port);
    let projects = get_json(&format!("{origin}/api/projects"));
    let id = projects
        .as_array()
        .or_else(|| projects["projects"].as_array())
        .expect("the projects")
        .iter()
        .find(|p| p["name"] == PROJECT)
        .and_then(|p| p["id"].as_str())
        .expect("the large project")
        .to_string();
    let api = format!("{origin}/api/projects/{id}");
    for turn in ["first", "second"] {
        let decisions = timed(&format!("decision store read, {turn}"), || {
            get_json(&format!("{api}/decisions"))
        });
        assert!(decisions.to_string().contains("Agreed with the team."));
        let gate = timed(&format!("export gate read, {turn}"), || {
            get_json(&format!("{api}/review/export-gate"))
        });
        assert!(gate.is_object(), "{gate}");
    }

    let opened = Instant::now();
    let at = |what: &str| {
        println!(
            "at size: {what}: {:.2} s after Open",
            opened.elapsed().as_secs_f64()
        );
    };
    stack.open_project(PROJECT, &INSPECTION);
    stack.wait_for(
        "the Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    at("the results are drawn");
    stack.click(".kind-tab", "Queue");
    stack.wait_for("the first rule's header", "T.count('.queue-hdr') > 0");
    at("the Queue table is drawn");
    stack.wait_for(
        "Confirm all can be pressed",
        "T.all('.queue-hdr button').some(e => e.textContent.includes('Confirm all') && !e.disabled)",
    );
    at("Confirm all can be pressed");
    stack.assert_no_model_calls();
}
