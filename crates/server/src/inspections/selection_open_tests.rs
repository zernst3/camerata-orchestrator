//! #1602: a saved inspection opens with the whole rule library for its stacks and each repo's own
//! selection ticked, an older inspection gets its selection rebuilt and saved once, and a draft
//! saved from the old opening (the findings' short list, nothing ticked) is repaired.
//!
//! Every test here drives `GET /api/onboard/draft` and reads the draft and the inspection file as
//! JSON, so the same tests ran red against the build before the fix.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::onboard::{AuditedRef, ProposedRule, RepoStack, ScanReport, SelectedRule};
use crate::scan_ledger::RuleTier;
use crate::AppState;

const API: &str = "acme/api";
const WEB: &str = "acme/web";
const AT: &str = "2026-12-01T10:00:00Z";

fn rule_with_options(id: &str, domain: &str) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, domain);
    rule.options = ["a", "b"]
        .into_iter()
        .map(|o| camerata_rules::RuleOption {
            id: o.to_string(),
            label: o.to_uppercase(),
            directive: format!("{id}: do it the {o} way"),
            why: String::new(),
            remediation: None,
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
            violates: false,
        })
        .collect();
    rule.default_option = Some("a".to_string());
    rule
}

/// The rules the fixture inspection ran with.
fn library() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for (id, domain) in [
        ("ACME-ALL-1", "universal"),
        ("ACME-ALL-2", "universal"),
        ("ACME-RUST-1", "rust"),
        ("ACME-TS-1", "typescript"),
        ("ACME-UNUSED-1", "universal"),
    ] {
        set.push(rule_with_options(id, domain));
    }
    set
}

/// What the fixture's scan ran: each rule with its repos.
fn ran() -> Vec<SelectedRule> {
    let sel = |id: &str, repos: &[&str]| SelectedRule {
        id: id.to_string(),
        directive: format!("{id}: do it the a way"),
        repos: repos.iter().map(|r| r.to_string()).collect(),
    };
    vec![
        sel("ACME-ALL-1", &[API, WEB]),
        sel("ACME-ALL-2", &[API]),
        sel("ACME-RUST-1", &[API]),
        sel("ACME-TS-1", &[WEB]),
    ]
}

fn stack(repo: &str, language: &str) -> RepoStack {
    RepoStack {
        repo: repo.to_string(),
        languages: vec![language.to_string()],
        frameworks: Vec::new(),
        ai_signals: Vec::new(),
        chain_libraries: Vec::new(),
    }
}

/// A finished two-repo inspection (`acme/api` Rust, `acme/web` TypeScript) saved the way an
/// older build saved it: the union of audited ids, a ledger, the fingerprint of [`ran`] and the
/// findings' short list as its proposed rules, and no selection.
fn older_inspection() -> ScanReport {
    let rules = library();
    let mut r = ScanReport::gated(&[API.to_string(), WEB.to_string()]);
    r.gated = false;
    r.message = None;
    r.stacks = vec![stack(API, "Rust"), stack(WEB, "TypeScript")];
    r.provenance.audited_refs = [API, WEB]
        .iter()
        .map(|repo| AuditedRef {
            repo: repo.to_string(),
            sha: Some("abc".to_string()),
            branch: Some("main".to_string()),
            ..AuditedRef::default()
        })
        .collect();
    r.provenance.started_at = AT.to_string();
    r.provenance.finished_at = AT.to_string();
    r.provenance.audited_rule_ids = ran().iter().map(|s| s.id.clone()).collect();
    r.provenance.rules_fingerprint =
        crate::scan_cache::rules_fingerprint_with_content(ran().iter().map(|s| {
            (
                s.id.as_str(),
                s.repos.as_slice(),
                rules
                    .get_by_id(&s.id)
                    .map(camerata_rules::Rule::content_hash),
            )
        }));
    for s in ran() {
        r.ledger.note_rule_scope(&s.id, &s.repos);
        for repo in &s.repos {
            r.ledger
                .record_rule(repo, s.id.clone(), RuleTier::Semantic, true, None, 2, 0);
        }
    }
    // The audit report's short list, built from the findings: one rule, for no repo in
    // particular.
    let mut short: ProposedRule = crate::onboard::propose_rules_from_library(&rules, &[])
        .into_iter()
        .find(|p| p.id == "ACME-ALL-1")
        .unwrap();
    short.title = "Short list rule".to_string();
    r.proposed_rules = vec![short];
    r
}

/// A state over a fresh folder with one project, active, holding [`older_inspection`] with its
/// copy of the rules kept beside it, and the folder (kept alive by the caller).
fn project_with_older_inspection() -> (AppState, String, TempDir) {
    let dir = TempDir::new().unwrap();
    let state = AppState::from_data_dir(dir.path());
    let project = state
        .projects
        .create("P", vec![API.to_string(), WEB.to_string()])
        .unwrap();
    assert!(state.projects.set_active(&project.id));
    state.set_last_scan(project.id.clone(), older_inspection());
    assert!(state
        .inspections
        .attach_rule_snapshot(&project.id, &library())
        .unwrap());
    (state, project.id, dir)
}

/// The project's inspection file as JSON.
fn inspection_file(state: &AppState, pid: &str) -> serde_json::Value {
    let path = state
        .inspections
        .file_for(pid)
        .expect("a file-backed store");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Make the stored entry look exactly like one an older build wrote: no selection field.
fn strip_selection(state: &AppState, pid: &str) -> AppState {
    let path = state.inspections.file_for(pid).unwrap();
    let mut file = inspection_file(state, pid);
    file["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("selected_rules");
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    // A fresh state over the same folder reads the file back, as the app does at start.
    let data_dir = path.parent().unwrap().parent().unwrap();
    let reopened = AppState::from_data_dir(data_dir);
    assert!(reopened.projects.set_active(pid));
    reopened
}

async fn read_draft(state: &AppState) -> serde_json::Value {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/onboard/draft")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn ids(v: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = v
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn proposed_ids(draft: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = draft["scan"]["proposed_rules"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| r["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

#[tokio::test]
async fn a_saved_inspection_opens_with_the_whole_rule_library_not_the_findings_short_list() {
    let (state, _pid, _dir) = project_with_older_inspection();
    let draft = read_draft(&state).await;
    assert_eq!(
        proposed_ids(&draft),
        [
            "ACME-ALL-1",
            "ACME-ALL-2",
            "ACME-RUST-1",
            "ACME-TS-1",
            "ACME-UNUSED-1"
        ],
        "the rule table is the library the inspection ran with"
    );
    // The review is the inspection's report, untouched.
    assert_eq!(
        draft["audit"]["proposed_rules"][0]["title"],
        "Short list rule"
    );
}

#[tokio::test]
async fn each_repo_opens_with_the_rules_it_ran_ticked() {
    let (state, _pid, _dir) = project_with_older_inspection();
    let draft = read_draft(&state).await;
    assert_eq!(
        ids(&draft["repo_selection"][API]),
        ["ACME-ALL-1", "ACME-ALL-2", "ACME-RUST-1"]
    );
    assert_eq!(
        ids(&draft["repo_selection"][WEB]),
        ["ACME-ALL-1", "ACME-TS-1"]
    );
    // Each rule ran under its default option, which is the option ticked.
    assert_eq!(draft["chosen"][format!("{API}\u{0}ACME-RUST-1")], "a");
    assert_eq!(
        draft["rule_selection_note"],
        "Rules this inspection ran, rebuilt from its record (verified)"
    );
}

#[tokio::test]
async fn an_older_inspection_is_backfilled_once_and_not_rewritten_on_the_second_open() {
    let (state, pid, _dir) = project_with_older_inspection();
    let state = strip_selection(&state, &pid);
    assert!(inspection_file(&state, &pid)["entries"][0]
        .get("selected_rules")
        .is_none());

    read_draft(&state).await;
    let path = state.inspections.file_for(&pid).unwrap();
    let after_first = std::fs::read(&path).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&after_first).unwrap();
    let rows = file["entries"][0]["selected_rules"]
        .as_array()
        .expect("the rebuilt selection is saved on the entry")
        .clone();
    let mut pairs: Vec<(String, String)> = rows
        .iter()
        .map(|r| {
            (
                r["id"].as_str().unwrap().to_string(),
                r["repo"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    pairs.sort();
    let want: Vec<(String, String)> = [
        ("ACME-ALL-1", API),
        ("ACME-ALL-1", WEB),
        ("ACME-ALL-2", API),
        ("ACME-RUST-1", API),
        ("ACME-TS-1", WEB),
    ]
    .iter()
    .map(|(i, r)| (i.to_string(), r.to_string()))
    .collect();
    assert_eq!(pairs, want);
    assert!(rows.iter().all(|r| r["source"]
        == serde_json::json!({ "kind": "reconstructed", "fingerprint_verified": true })));

    // The second opening reads it back and writes nothing.
    read_draft(&state).await;
    assert_eq!(std::fs::read(&path).unwrap(), after_first);
}

#[tokio::test]
async fn a_draft_saved_from_the_old_opening_is_repaired_and_keeps_the_review() {
    let (state, pid, _dir) = project_with_older_inspection();
    let entry = state.inspections.latest(&pid).unwrap();
    // What the old opening saved: the report as the scan (the short list), every repo empty,
    // and the operator's review work since.
    let report = serde_json::to_value(&entry.report).unwrap();
    state.draft.save(
        &pid,
        serde_json::json!({
            "scan": report.clone(),
            "audit": report,
            "repo_selection": { API: [], WEB: [] },
            "chosen": {},
            "viewed_repo": API,
            "review_log": { "review_groups": { "kept": { "active_ms": 7 } } },
            "from_inspection": entry.id,
        }),
    );

    let draft = read_draft(&state).await;
    assert_eq!(proposed_ids(&draft).len(), 5, "{:?}", proposed_ids(&draft));
    assert_eq!(
        ids(&draft["repo_selection"][API]),
        ["ACME-ALL-1", "ACME-ALL-2", "ACME-RUST-1"]
    );
    assert_eq!(
        ids(&draft["repo_selection"][WEB]),
        ["ACME-ALL-1", "ACME-TS-1"]
    );
    assert_eq!(draft["review_log"]["review_groups"]["kept"]["active_ms"], 7);
    assert_eq!(draft["viewed_repo"], API);
    // Saved repaired, so the next read is the same.
    assert_eq!(state.draft.load(&pid).unwrap(), draft);
}

#[tokio::test]
async fn a_draft_the_operator_ticked_is_not_touched() {
    let (state, pid, _dir) = project_with_older_inspection();
    let entry = state.inspections.latest(&pid).unwrap();
    let first = read_draft(&state).await;
    let mut mine = first.clone();
    mine["repo_selection"][API] = serde_json::json!(["ACME-UNUSED-1"]);
    mine["from_inspection"] = serde_json::json!(entry.id);
    state.draft.save(&pid, mine.clone());
    assert_eq!(read_draft(&state).await, mine);
}
