//! The seed command: a fixture run and its overlays load into a data directory through the
//! server's own stores, and the result opens as the review project the smoke checklist expects.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::review_view::{
    EngineCheckLane, ExportGateView, HoldReason, Marker, QueueView, ReviewCounts,
    ReviewSettingsView, ReviewShellView, SitesPage, TreeLevel, TreeView,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tower::ServiceExt;

use super::{seed_review, store_dir, SeedError, SeedOptions, Seeded, Variant};
use crate::release_gate::{assemble_package, release, CheckId, ReleaseError};
use crate::report_export::{build_report_json, render_data_json, ReportOptions, ReviewedReport};
use crate::{router, AppState};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/review-demo")
}

fn fixture_json(file: &str) -> Value {
    let text = std::fs::read_to_string(fixture_dir().join(file)).expect("fixture file");
    serde_json::from_str(&text).expect("fixture json")
}

async fn seed(variant: Variant) -> (tempfile::TempDir, Seeded) {
    let dir = tempfile::tempdir().expect("temp dir");
    let seeded = seed_review(
        &fixture_dir(),
        dir.path(),
        &SeedOptions {
            variant,
            force: false,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("the seed must succeed: {e}"));
    (dir, seeded)
}

/// A server opened on the seeded directory from scratch, as the liveview build opens it.
fn reopen(seeded: &Seeded) -> (AppState, axum::Router) {
    let state = AppState::from_data_dir(&seeded.store_dir);
    let app = router(state.clone());
    (state, app)
}

async fn call(app: &axum::Router, method: &str, uri: &str) -> (StatusCode, String) {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn get<T: DeserializeOwned>(
    app: &axum::Router,
    seeded: &Seeded,
    what: &str,
    tail: &str,
) -> T {
    let uri = format!("/api/projects/{}/{tail}", seeded.project_id);
    let (status, body) = call(app, "GET", &uri).await;
    assert_eq!(status, 200, "{what}: {body}");
    serde_json::from_str(&body).unwrap_or_else(|e| panic!("{what} does not parse: {e}\n{body}"))
}

/// The (path, line) of the fixture site `id`, in the run the variant ends on.
fn place_of(id: &str, variant: Variant) -> (String, usize) {
    let run = fixture_json("run.json");
    let mut sites: Vec<Value> = run["sites"].as_array().unwrap().clone();
    sites.extend(run["thrown_out"].as_array().unwrap().iter().cloned());
    if matches!(variant, Variant::Moved | Variant::MovedClean) {
        let moved = fixture_json("moved.json");
        sites.extend(moved["new_sites"].as_array().unwrap().iter().cloned());
    }
    let site = sites
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no fixture site {id}"));
    let mut line = site["line"].as_u64().unwrap() as usize;
    if matches!(variant, Variant::Moved | Variant::MovedClean) {
        let moved = fixture_json("moved.json");
        if let Some(m) = moved["moves"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["site"] == id)
        {
            line = m["line"].as_u64().unwrap() as usize;
        }
    }
    (site["path"].as_str().unwrap().to_string(), line)
}

type Held = (HoldReason, String, usize);

fn sorted(mut rows: Vec<Held>) -> Vec<Held> {
    rows.sort_by_key(|(reason, path, line)| (reason.phrase(), path.clone(), *line));
    rows
}

/// The rows the fixture says the release gate must refuse for `variant`, as (reason, path, line).
fn expected_held(variant: Variant) -> Vec<Held> {
    let overlays = fixture_json("overlays.json");
    let key = match variant {
        Variant::Base | Variant::Scale => "base",
        Variant::Moved => "moved",
        Variant::MovedClean => "moved_clean",
        Variant::Clean | Variant::Pack | Variant::CleanBeforeKeyValues => "clean",
    };
    let rows: Vec<Held> = overlays["expected_held"][key]
        .as_array()
        .expect("expected_held lists the variant")
        .iter()
        .map(|h| {
            let reason: HoldReason =
                serde_json::from_value(h["reason"].clone()).expect("a hold reason");
            let (path, line) = place_of(h["site"].as_str().unwrap(), variant);
            (reason, path, line)
        })
        .collect();
    sorted(rows)
}

fn view_rows(view: &ExportGateView) -> Vec<Held> {
    sorted(
        view.held
            .iter()
            .chain(&view.merged_without_decision)
            .map(|h| (h.reason, h.path.clone(), h.line))
            .collect(),
    )
}

/// How many rows carry each marker, over every site of the run (read page by page from the
/// category nodes, as the tree screen reads them).
async fn marker_counts(
    app: &axum::Router,
    seeded: &Seeded,
) -> std::collections::HashMap<Marker, usize> {
    let tree: TreeView = get(app, seeded, "the tree", "review/tree").await;
    let mut counts = std::collections::HashMap::new();
    let mut rows = 0;
    for node in tree.nodes.iter().filter(|n| n.level == TreeLevel::Category) {
        let page: SitesPage = get(
            app,
            seeded,
            "a node's sites",
            &format!("review/sites?node={}", node.id),
        )
        .await;
        assert!(
            page.next_cursor.is_none(),
            "the fixture is small: one page a node"
        );
        rows += page.rows.len();
        for row in &page.rows {
            for marker in &row.markers {
                *counts.entry(*marker).or_insert(0) += 1;
            }
        }
    }
    counts.insert(
        Marker::Held,
        counts.get(&Marker::Held).copied().unwrap_or(0),
    );
    assert_eq!(rows, seeded.shell.counts.total, "every site is on a page");
    counts
}

// ── the seed loads the run and its overlays ──────────────────────────────────────────────

#[tokio::test]
async fn seed_review_loads_a_fixture_run_with_its_overlays() {
    let (_dir, seeded) = seed(Variant::Base).await;
    assert_eq!(seeded.run_ids.len(), 1);
    let (_state, app) = reopen(&seeded);

    // The shell: the counts the progress strip shows.
    let shell: ReviewShellView = get(&app, &seeded, "the shell", "review").await;
    assert_eq!(shell.run_id, seeded.run_ids[0]);
    assert_eq!(
        shell.counts,
        ReviewCounts {
            total: 32,
            unresolved: 16,
            confirmed: 11,
            ignored: 1,
            awaiting_client: 1,
            false_positive: 2,
            tech_debt: 1,
            merged: 1,
            held: 11,
        }
    );
    assert!(shell.group_reviewed);
    assert_eq!(
        (
            shell.stale.stale_decisions,
            shell.stale.stale_edits,
            shell.stale.moved
        ),
        (0, 0, 0),
        "nothing is stale in the base variant"
    );
    assert_eq!(shell.stale.new_since_decision, 0);

    // The line: two inside the budget of two, two over it (critical, severe reach), two below.
    assert_eq!(shell.budget.budget, 2);
    assert_eq!(
        (
            shell.budget.candidates,
            shell.budget.escalated,
            shell.budget.over_budget
        ),
        (6, 4, 2)
    );
    let queue: QueueView = get(&app, &seeded, "the queue", "review/queue").await;
    assert_eq!(queue.escalated.len(), 4);
    assert_eq!(queue.below_total, 2);

    // The tree: nodes and markers, never a site.
    let tree: TreeView = get(&app, &seeded, "the tree", "review/tree").await;
    assert!(!tree.nodes.is_empty());

    // The states the smoke checklist and the click-through tests exercise, one row each at least.
    let markers = marker_counts(&app, &seeded).await;
    let n = |m: Marker| markers.get(&m).copied().unwrap_or(0);
    assert_eq!(
        n(Marker::Held),
        11,
        "one row of each held kind, the two critical secrets and the four highs nobody decided"
    );
    assert_eq!(n(Marker::Escalated), 4, "the queue");
    assert_eq!(n(Marker::OverBudget), 2, "escalated past the budget");
    assert_eq!(n(Marker::Candidate), 2, "below the line");
    // The group reviewer's outlier, and the row the engine marks because its evidence is unverified.
    assert_eq!(n(Marker::Outlier), 2);
    assert_eq!(n(Marker::Edited), 3);
    assert_eq!(n(Marker::PossibleDuplicate), 1);
    assert_eq!(
        (
            n(Marker::Stale),
            n(Marker::Moved),
            n(Marker::NewSinceDecision)
        ),
        (0, 0, 0)
    );

    // The Engine Check lane: cards drawn, one Yes, one uncorrected No, one corrected No.
    let lane: EngineCheckLane = get(&app, &seeded, "the lane", "review/engine-check").await;
    assert!(lane.drawn >= 3, "{} cards", lane.drawn);
    let judged: Vec<_> = lane
        .cards
        .iter()
        .filter_map(|c| c.verdict.as_ref())
        .collect();
    assert_eq!(judged.len(), 3);
    assert_eq!(judged.iter().filter(|v| v.right).count(), 1);
    assert_eq!(
        judged
            .iter()
            .filter(|v| !v.right && v.correction.is_none())
            .count(),
        1
    );
    assert_eq!(
        judged
            .iter()
            .filter(|v| !v.right && v.correction.is_some())
            .count(),
        1
    );

    // The settings the fixture set.
    let settings: ReviewSettingsView = get(&app, &seeded, "the settings", "review/settings").await;
    assert_eq!(settings.escalation.floor, 2);
    assert_eq!(settings.engine_check.sample_size_per_run, 40);

    // The reviewed report: the overlay applied, one edit in each state the base variant has.
    let report: Value = get(&app, &seeded, "the reviewed report", "reviewed-report").await;
    assert_eq!(report["applied_edit_ids"].as_array().unwrap().len(), 3);
    assert_eq!(report["stale"].as_array().unwrap().len(), 0);
    assert_eq!(report["merges"].as_array().unwrap().len(), 1);
    assert_eq!(report["held"].as_array().unwrap().len(), 11);
    assert_eq!(report["findings"].as_array().unwrap().len(), 32);
}

#[tokio::test]
async fn seed_clean_variant_releases_every_held_row() {
    let (_dir, seeded) = seed(Variant::Clean).await;
    assert_eq!(seeded.run_ids.len(), 1, "one inspection, like the base");
    let (state, app) = reopen(&seeded);

    // Nothing is held: the shell, the panel and the release gate over the very bytes it would
    // ship agree, so the export panel shows its button and the package ships.
    let shell: ReviewShellView = get(&app, &seeded, "the shell", "review").await;
    assert_eq!(shell.counts.held, 0, "{:?}", shell.counts);
    assert_eq!(shell.counts.total, 32, "the same run as the base variant");
    let gate: ExportGateView = get(&app, &seeded, "the gate", "review/export-gate").await;
    assert!(view_rows(&gate).is_empty(), "{gate:?}");
    let latest = state.inspections().latest(&seeded.project_id).unwrap();
    let (_, reviewed) = crate::edits::routes::review_of(&state, &seeded.project_id, &latest);
    assert_eq!(
        gate_refusals(&reviewed),
        None,
        "the release gate lets the clean project ship"
    );
    let report: Value = get(&app, &seeded, "the reviewed report", "reviewed-report").await;

    // The held rows are released by decisions, not dropped: every site is still on a page, and
    // the Engine Check No on sql-11 has its correction (the lane still draws the card).
    let rows = all_rows(&app, &seeded).await;
    assert_eq!(rows.len(), 32);
    let lane: EngineCheckLane = get(&app, &seeded, "the lane", "review/engine-check").await;
    let uncorrected = lane
        .cards
        .iter()
        .filter_map(|c| c.verdict.as_ref())
        .filter(|v| !v.right && v.correction.is_none())
        .count();
    assert_eq!(uncorrected, 0, "every No has its correction");
    assert_eq!(
        lane.cards.iter().filter(|c| c.verdict.is_some()).count(),
        3,
        "the same three verdicts as the base variant"
    );

    // The other states are untouched: the line and the edits; the merges are the base one and
    // the one recorded for the row the engine had merged on its own.
    assert_eq!(shell.budget.escalated, 4);
    assert_eq!(report["applied_edit_ids"].as_array().unwrap().len(), 3);
    assert_eq!(report["merges"].as_array().unwrap().len(), 2);
}

/// #790: the clean project, then the rerun after the code moved. The earlier inspection's release
/// gate refuses nothing, so its page shows the Export button; the latest holds what the fixture
/// says.
#[tokio::test]
async fn seed_moved_clean_variant_leaves_nothing_held_on_the_earlier_inspection() {
    let (_dir, seeded) = seed(Variant::MovedClean).await;
    assert_eq!(
        seeded.run_ids.len(),
        2,
        "two inspections, like the moved variant"
    );
    let (state, app) = reopen(&seeded);
    let entries = state.inspections().list(&seeded.project_id);
    assert_eq!(entries.len(), 2);
    // The list is newest first: the earlier inspection is the second entry. The latest holds the
    // highs the move left without a decision (#1133), so reading the first entry would fail.
    let earlier = &entries[1].id;
    let gate: ExportGateView = get(
        &app,
        &seeded,
        "the earlier inspection's gate",
        &format!("review/export-gate?inspection={earlier}"),
    )
    .await;
    assert!(view_rows(&gate).is_empty(), "{gate:?}");
}

/// A real stage 2 records the escalation block in the scan ledger; the export prints it in its
/// methodology. A seeded project must carry the same block, or the export of a seeded project
/// states nothing about the line.
#[tokio::test]
async fn a_seeded_project_carries_the_escalation_block_in_its_ledger() {
    for variant in [Variant::Base, Variant::Clean, Variant::Moved] {
        let (_dir, seeded) = seed(variant).await;
        let (state, _app) = reopen(&seeded);
        let latest = state.inspections().latest(&seeded.project_id).unwrap();
        let (_, reviewed) = crate::edits::routes::review_of(&state, &seeded.project_id, &latest);
        let block = reviewed
            .report()
            .as_scan_report()
            .ledger
            .escalation()
            .unwrap_or_else(|| panic!("{variant:?}: the ledger has no escalation block"))
            .clone();
        // The fixture's line: no rate, a floor of two, over ten thousand counted lines; six
        // candidates of which four are escalated (two of them past the budget).
        assert_eq!(block.rate_per_kloc, 0.0, "{variant:?}");
        assert_eq!(
            (block.floor, block.counted_lines, block.budget),
            (2, 10_000, 2),
            "{variant:?}"
        );
        assert_eq!(
            (block.candidates, block.escalated, block.over_budget),
            (6, 4, 2),
            "{variant:?}"
        );
        assert_eq!(
            block.total_sites,
            reviewed.report().as_scan_report().findings.len()
        );
        assert_eq!(
            block.by_reason.values().sum::<usize>(),
            4,
            "{variant:?}: {block:?}"
        );
        assert_eq!(
            block.sentence(),
            "Escalated 4 of a budget of 2 (2 over, all secret exposure or cross-tenant access at high or critical)",
            "{variant:?}"
        );
    }
}

/// The export evidence re-check (#559) reads the ledger's rule tiers and the model birth marks
/// (#546) to tell a deterministic row from a model-written one. A seeded report must carry both,
/// as a real scan does, and the clean seed must have no hold for the re-check to find.
#[tokio::test]
async fn the_seeded_report_carries_the_tiers_and_birth_marks_the_export_recheck_reads() {
    let (_dir, seeded) = seed(Variant::Clean).await;
    let (state, _app) = reopen(&seeded);
    let entry = state.inspections().latest(&seeded.project_id).unwrap();
    let report = entry.report.clone();
    let tier = |rule: &str| {
        report
            .ledger
            .rules()
            .find(|e| e.rule_id == rule)
            .map(|e| e.tier)
    };
    assert_eq!(
        tier("SEC-NO-RAW-SQL-CONCAT-1"),
        Some(crate::scan_ledger::RuleTier::Deterministic),
        "a floor rule is recorded as deterministic"
    );
    assert_eq!(
        tier("SEC-AUTHZ-4"),
        Some(crate::scan_ledger::RuleTier::Semantic),
        "a model-written rule is recorded as semantic"
    );
    let row = |rule: &str| {
        report
            .findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap_or_else(|| panic!("no {rule} row"))
    };
    assert!(
        !row("SEC-NO-RAW-SQL-CONCAT-1")
            .captures
            .contains_key(crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE),
        "a deterministic row carries no model birth mark"
    );
    assert!(
        row("SEC-AUTHZ-4")
            .captures
            .contains_key(crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE),
        "a model-written row carries its birth mark"
    );
    let sealed = report.seal();
    let clones = crate::export_recheck::RepoClones::from_sources([(
        "acme/portal".to_string(),
        seeded.clone_dir.clone(),
    )]);
    let holds = crate::export_recheck::find_holds(&sealed, &sealed.findings, &clones)
        .await
        .expect("the clone is at the inspected commit");
    assert!(
        holds.is_empty(),
        "the clean seed has no export re-check hold: {holds:?}"
    );
}

/// Spec U3: a merged row is always left out of a node batch, whoever sends the request. The
/// click-through's screen sends its own `except`; this sends none, so only the server's own hold
/// list stands between the batch and the row the engine merged with no merge decision behind it.
#[tokio::test]
async fn a_node_batch_writes_no_site_record_for_a_merged_without_decision_row() {
    let (_dir, seeded) = seed(Variant::Base).await;
    let (_state, app) = reopen(&seeded);
    let (path, line) = place_of("sql-10", Variant::Base);
    let node = "sub:SEC-NO-RAW-SQL-CONCAT-1/0";
    let page: SitesPage = get(
        &app,
        &seeded,
        "the sub-group's sites",
        &format!("review/sites?node={node}&limit=50"),
    )
    .await;
    let merged = page
        .rows
        .iter()
        .find(|r| r.path == path && r.line == line)
        .expect("sql-10 is in the sub-group");
    assert_eq!(merged.held, Some(HoldReason::MergedWithoutDecision));

    let body = serde_json::json!({
        "scope": { "node": node },
        "key": "",
        "state": "confirmed",
        "reason": "every query here concatenates a request value",
        "decided_by": "zach",
        // What the screen read: every site of the sub-group with its held flag.
        "seen_members": page.rows.iter().map(|r| serde_json::json!({
            "key": r.site_key,
            "held": r.held.is_some(),
        })).collect::<Vec<_>>(),
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/projects/{}/decisions", seeded.project_id))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let recorded: Value = serde_json::from_slice(&bytes).unwrap();
    let covered = recorded["decision"]["applies_to"].as_array().unwrap();
    assert!(
        !covered.iter().any(|k| *k == merged.site_key),
        "the batch covers a row merged with no decision behind it: {recorded}"
    );
    assert!(
        recorded["decision"]["except"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| *k == merged.site_key),
        "and it is named as left out: {recorded}"
    );
    // No site record was written for it either.
    let after: SitesPage = get(
        &app,
        &seeded,
        "the sub-group's sites",
        &format!("review/sites?node={node}&limit=50"),
    )
    .await;
    let row = after
        .rows
        .iter()
        .find(|r| r.site_key == merged.site_key)
        .unwrap();
    assert!(row.decision.is_none(), "{:?}", row.decision);
}

/// The viewer needs code: the seed makes a small git repository under the data folder whose
/// files hold each finding's snippet at its line, records it as the repo's checkout and as the
/// commit the inspection read, for every run the variant writes.
#[tokio::test]
async fn a_seeded_project_has_a_clone_whose_commit_holds_each_finding_at_its_line() {
    use crate::client_source::read::{source_for_read, SourceRead};
    use crate::onboard::source_file::{read_bytes, Origin};
    for variant in [Variant::Base, Variant::Moved] {
        let (dir, seeded) = seed(variant).await;
        let (state, _app) = reopen(&seeded);
        let SourceRead::Git {
            dir: clone, sha, ..
        } = source_for_read(&state, Some(&seeded.project_id), "acme/portal", None)
            .await
            .unwrap_or_else(|_| panic!("{variant:?}: the read is refused"))
        else {
            panic!("{variant:?}: the repo is not read through git at the inspected commit");
        };
        assert!(
            clone.starts_with(dir.path()),
            "{variant:?}: the clone is under the data folder"
        );
        assert_eq!(sha.len(), 40, "{variant:?}: {sha}");
        assert_eq!(seeded.clone_dir, clone);

        // Every row of the latest run: its snippet is at its line in the file, at that commit.
        let latest = state.inspections().latest(&seeded.project_id).unwrap();
        assert_eq!(latest.sha_for("acme/portal"), Some(sha.as_str()));
        let mut checked = 0;
        for f in latest
            .report
            .findings
            .iter()
            .chain(&latest.report.discarded)
        {
            let bytes = read_bytes(
                Origin::Git {
                    dir: &clone,
                    sha: &sha,
                },
                &f.path,
                1 << 20,
            )
            .await
            .unwrap_or_else(|e| panic!("{variant:?}: {} is not in the commit: {e:?}", f.path));
            let text = String::from_utf8(bytes).unwrap();
            let at = text.lines().nth(f.line - 1).unwrap_or_default();
            assert_eq!(
                at.trim(),
                f.snippet.lines().next().unwrap_or_default().trim(),
                "{variant:?}: {}:{}",
                f.path,
                f.line
            );
            checked += 1;
        }
        assert!(checked >= 32 - 1, "{variant:?}: {checked} rows checked");
    }
}

#[tokio::test]
async fn seed_moved_variant_produces_stale_records() {
    let (_dir, seeded) = seed(Variant::Moved).await;
    assert_eq!(seeded.run_ids.len(), 2, "the first run and the rerun");
    let (_state, app) = reopen(&seeded);

    let shell: ReviewShellView = get(&app, &seeded, "the shell", "review").await;
    assert_eq!(shell.run_id, seeded.run_ids[1], "the rerun is the latest");
    assert_eq!(
        shell.stale.stale_decisions, 1,
        "the decision on the moved row"
    );
    assert_eq!(
        shell.stale.stale_edits, 1,
        "the edit on the other moved row"
    );
    assert_eq!(
        shell.stale.moved, 2,
        "two rows changed their snippet and key"
    );
    assert_eq!(
        shell.stale.new_since_decision, 1,
        "the new row in the decided group"
    );

    // Each state of the moved variant is on a row a reviewer can open.
    let markers = marker_counts(&app, &seeded).await;
    let n = |m: Marker| markers.get(&m).copied().unwrap_or(0);
    assert_eq!(n(Marker::Moved), 2);
    assert!(n(Marker::Stale) >= 1, "the row with the stale decision");
    assert_eq!(n(Marker::NewSinceDecision), 1);

    // The reviewed report names the stale edit, and where its site went.
    let report: Value = get(&app, &seeded, "the reviewed report", "reviewed-report").await;
    let stale = report["stale"].as_array().unwrap();
    assert_eq!(stale.len(), 1);
    assert!(
        !stale[0]["current_key"].as_str().unwrap().is_empty(),
        "the engine found where the edited site went"
    );
    // 32 rows of the first run and the new one.
    assert_eq!(report["findings"].as_array().unwrap().len(), 33);

    // A row whose line moved and whose key did not keeps its decision.
    let (path, line) = place_of("sql-01", Variant::Moved);
    let row = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == path.as_str() && f["line"] == line)
        .expect("sql-01 at its new line");
    assert_eq!(row["line"], 47);
}

/// Every row of the run, read page by page from the category nodes.
async fn all_rows(
    app: &axum::Router,
    seeded: &Seeded,
) -> Vec<camerata_api_types::review_view::SiteRow> {
    let tree: TreeView = get(app, seeded, "the tree", "review/tree").await;
    let mut rows = Vec::new();
    for node in tree.nodes.iter().filter(|n| n.level == TreeLevel::Category) {
        let page: SitesPage = get(
            app,
            seeded,
            "a node's sites",
            &format!("review/sites?node={}", node.id),
        )
        .await;
        rows.extend(page.rows);
    }
    rows
}

#[tokio::test]
async fn a_stale_edit_on_a_moved_site_shows_on_the_moved_row() {
    let (_dir, seeded) = seed(Variant::Moved).await;
    let (_state, app) = reopen(&seeded);
    let edits: camerata_api_types::edits::EditsResp =
        get(&app, &seeded, "the edits", "edits").await;
    assert_eq!(edits.stale.len(), 1, "the seed leaves one stale edit");
    let moved_key = edits.stale[0].current_key.clone();
    assert!(!moved_key.is_empty(), "the engine found where it went");

    let rows = all_rows(&app, &seeded).await;
    let row = rows
        .iter()
        .find(|r| r.site_key == moved_key)
        .expect("the moved row is on a page");
    assert!(
        row.markers.contains(&Marker::Stale),
        "the moved row carries the Stale marker: {:?}",
        row.markers
    );
    assert!(
        row.edits
            .iter()
            .any(|e| e.id == edits.stale[0].edit.id && e.stale),
        "the moved row lists the stale edit with stale set: {:?}",
        row.edits
    );
    // The tree counts it on the row's node, not only in the shell.
    let tree: TreeView = get(&app, &seeded, "the tree", "review/tree").await;
    let stale_in_tree: usize = tree
        .nodes
        .iter()
        .filter(|n| n.level == TreeLevel::Category)
        .map(|n| n.counts.stale)
        .sum();
    assert!(
        stale_in_tree >= 2,
        "the stale decision and the stale edit: {stale_in_tree}"
    );
}

// ── refusing a data directory with something in it ───────────────────────────────────────

#[tokio::test]
async fn seed_refuses_a_non_empty_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("keep-me.txt");
    std::fs::write(&existing, "mine").unwrap();

    let refused = seed_review(&fixture_dir(), dir.path(), &SeedOptions::default()).await;
    assert!(
        matches!(refused, Err(SeedError::NotEmpty(_))),
        "a non-empty data dir is refused, got {refused:?}"
    );
    // Nothing was written and nothing was deleted.
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), "mine");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    assert!(!store_dir(dir.path()).exists());

    // With force the seed goes ahead beside what is there, and still deletes nothing.
    let forced = seed_review(
        &fixture_dir(),
        dir.path(),
        &SeedOptions {
            variant: Variant::Base,
            force: true,
        },
    )
    .await
    .expect("force seeds a non-empty dir");
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), "mine");
    assert!(store_dir(dir.path()).join("projects.json").exists());

    // A second forced seed adds a second project and leaves the first as it was.
    let again = seed_review(
        &fixture_dir(),
        dir.path(),
        &SeedOptions {
            variant: Variant::Base,
            force: true,
        },
    )
    .await
    .expect("a second forced seed");
    assert_ne!(again.project_id, forced.project_id);
    let state = AppState::from_data_dir(&store_dir(dir.path()));
    assert!(state.inspections().latest(&forced.project_id).is_some());
    assert!(state.inspections().latest(&again.project_id).is_some());
}

// ── the release gate refuses exactly the held rows the fixture declares ───────────────────

/// The package for `reviewed`, around a stand-in PDF, through the gate: the problems per check as
/// held row, or `None` when the gate let it through.
fn gate_refusals(reviewed: &ReviewedReport) -> Option<Vec<Held>> {
    let options = ReportOptions {
        client_name: "Acme Corporation".to_string(),
        ..ReportOptions::default()
    };
    let json = build_report_json(reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        reviewed,
        None,
        &options,
        "acme-portal-inspection",
        (json, data, b"%PDF-1.7 stand-in for the seed tests".to_vec()),
    )
    .expect("the package assembles");
    match release(package) {
        Ok(_) => None,
        Err(ReleaseError::Blocked(failure)) => {
            let mut rows = Vec::new();
            for outcome in &failure.report.checks {
                for p in outcome
                    .problems
                    .iter()
                    .filter(|p| p.file == "json/inspection.json")
                {
                    let Some(mut reason) = reason_of(outcome.check) else {
                        continue;
                    };
                    // One check covers three reasons; the problem's words say which.
                    if reason == HoldReason::CriticalWithoutDecision {
                        if p.message.contains("unsure") {
                            reason = HoldReason::UnsureWithoutDecision;
                        } else if p.message.contains("shown at high severity") {
                            reason = HoldReason::HighWithoutDecision;
                        }
                    }
                    if let Some((path, line)) = p.location.rsplit_once(" line ") {
                        rows.push((reason, path.to_string(), line.parse().unwrap()));
                    }
                }
            }
            // A major or unsure row another check also refuses is one held row, under that
            // check's reason, as the panel lists it (#1133): one decision clears both.
            let held_otherwise: std::collections::HashSet<(String, usize)> = rows
                .iter()
                .filter(|(reason, _, _)| !reason.needs_own_decision())
                .map(|(_, path, line)| (path.clone(), *line))
                .collect();
            rows.retain(|(reason, path, line)| {
                !reason.needs_own_decision() || !held_otherwise.contains(&(path.clone(), *line))
            });
            Some(sorted(rows))
        }
        Err(other) => panic!("the package could not be assembled: {other}"),
    }
}

fn reason_of(check: CheckId) -> Option<HoldReason> {
    match check {
        CheckId::Content => Some(HoldReason::JunkContent),
        CheckId::EvidenceUnverified => Some(HoldReason::EvidenceUnverified),
        CheckId::RestoredWithoutDecision => Some(HoldReason::RestoredWithoutDecision),
        CheckId::SplitOutWithoutDecision => Some(HoldReason::SplitOutWithoutDecision),
        CheckId::MergedWithoutDecision => Some(HoldReason::MergedWithoutDecision),
        CheckId::EngineCheckNoWithoutCorrection => Some(HoldReason::EngineCheckNoWithoutCorrection),
        CheckId::CriticalOrUnsureWithoutDecision => Some(HoldReason::CriticalWithoutDecision),
        _ => None,
    }
}

#[tokio::test]
async fn seeded_project_export_is_blocked_by_exactly_the_seeded_held_rows() {
    for variant in [Variant::Base, Variant::Moved] {
        let (_dir, seeded) = seed(variant).await;
        let (state, app) = reopen(&seeded);
        let expected = expected_held(variant);
        assert!(!expected.is_empty(), "{variant:?}: the fixture holds rows");

        // What the export panel lists.
        let gate: ExportGateView =
            get(&app, &seeded, "the export gate", "review/export-gate").await;
        assert_eq!(view_rows(&gate), expected, "{variant:?}: the panel");

        // What the gate refuses, over the very bytes it would ship.
        let latest = state.inspections().latest(&seeded.project_id).unwrap();
        let (_, reviewed) = crate::edits::routes::review_of(&state, &seeded.project_id, &latest);
        let refused = gate_refusals(&reviewed).expect("the gate must refuse the seeded project");
        assert_eq!(refused, expected, "{variant:?}: the gate");
    }
}

/// One hold set (WO16d F1): the shell's held count, `/reviewed-report`'s `held`, the export
/// panel and the release gate's refusals are the same rows. The engine-merged row with no
/// decision behind it (sql-10) and the junk row (sql-12) exist only on the sealed report, so a
/// screen that read the raw report's hold list showed fewer rows than the gate refused; a merge
/// the reviewer already ruled on is not held at all (it has its ruling).
#[tokio::test]
async fn the_shell_the_reviewed_report_the_panel_and_the_gate_hold_the_same_rows() {
    for variant in [Variant::Base, Variant::Moved, Variant::Clean] {
        let (_dir, seeded) = seed(variant).await;
        let (state, app) = reopen(&seeded);
        let shell: ReviewShellView = get(&app, &seeded, "the shell", "review").await;
        let panel: ExportGateView =
            get(&app, &seeded, "the export gate", "review/export-gate").await;
        let report: Value = get(&app, &seeded, "the reviewed report", "reviewed-report").await;

        // The reviewed report's held keys, as (path, line) through its own rows.
        let places: std::collections::HashMap<String, (String, usize)> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["site_key"].as_str().unwrap().to_string(),
                    (
                        f["path"].as_str().unwrap().to_string(),
                        f["line"].as_u64().unwrap() as usize,
                    ),
                )
            })
            .collect();
        let mut on_report: Vec<(String, usize)> = report["held"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| {
                places
                    .get(k.as_str().unwrap())
                    .unwrap_or_else(|| panic!("{variant:?}: held key {k} is not a row"))
                    .clone()
            })
            .collect();
        on_report.sort();
        let mut on_panel: Vec<(String, usize)> = view_rows(&panel)
            .into_iter()
            .map(|(_, path, line)| (path, line))
            .collect();
        on_panel.sort();
        assert_eq!(
            on_report, on_panel,
            "{variant:?}: /reviewed-report and the panel"
        );
        assert_eq!(
            shell.counts.held,
            on_report.len(),
            "{variant:?}: the shell's count and /reviewed-report"
        );

        let latest = state.inspections().latest(&seeded.project_id).unwrap();
        let (_, reviewed) = crate::edits::routes::review_of(&state, &seeded.project_id, &latest);
        let mut refused: Vec<(String, usize)> = gate_refusals(&reviewed)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, path, line)| (path, line))
            .collect();
        refused.sort();
        assert_eq!(
            on_report, refused,
            "{variant:?}: /reviewed-report and the gate"
        );
    }
}

#[tokio::test]
async fn an_uncorrected_engine_check_no_is_still_refused_after_a_rerun() {
    // The No was given on the first run; the rerun (the moved variant) has the same site under
    // the same key and no verdict of its own.
    let (_dir, seeded) = seed(Variant::Moved).await;
    let (state, app) = reopen(&seeded);
    let (path, line) = place_of("sql-11", Variant::Moved);
    let want: Held = (HoldReason::EngineCheckNoWithoutCorrection, path, line);

    let gate: ExportGateView = get(&app, &seeded, "the export gate", "review/export-gate").await;
    assert!(
        view_rows(&gate).contains(&want),
        "the panel still lists the row: {:?}",
        view_rows(&gate)
    );
    let latest = state.inspections().latest(&seeded.project_id).unwrap();
    let (_, reviewed) = crate::edits::routes::review_of(&state, &seeded.project_id, &latest);
    let refused = gate_refusals(&reviewed).expect("the gate must refuse the seeded project");
    assert!(
        refused.contains(&want),
        "the export is refused naming the site: {refused:?}"
    );
}

// ── a loader that forgets the Engine Check's evidence lets the gate pass silently ─────────

/// The non-test source files, relative to the crate's `src`.
fn source_files() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let is_test = name == "tests.rs"
                    || name == "test_support.rs"
                    || name.ends_with("_tests.rs")
                    || rel
                        .split('/')
                        .any(|part| part == "tests" || part.ends_with("_tests"));
                if !is_test {
                    out.push((rel, std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

/// There is one hold function (WO16d F1). Production code asks `hold_set` which rows are held;
/// the raw reasons (`held_keys`) are read only by it, and the gate's rows (`gate_holds`) only by
/// it and by the review view, which builds the export panel and the shell's count from the same
/// rows. A new reader that rebuilds its own list from either fails here.
#[test]
fn nothing_but_the_one_hold_function_reads_the_raw_hold_reasons() {
    for (file, text) in source_files() {
        for (name, allowed) in [
            ("held_keys(", &["decisions.rs", "release_gate/holds.rs"][..]),
            (
                "gate_holds(",
                &["release_gate/holds.rs", "review_view.rs"][..],
            ),
        ] {
            if allowed.contains(&file.as_str()) {
                continue;
            }
            for (n, line) in text.lines().enumerate() {
                let code = line.trim_start();
                assert!(
                    code.starts_with("//") || !code.contains(name),
                    "{file}:{}: calls {name} directly; ask release_gate::holds::hold_set instead",
                    n + 1
                );
            }
        }
    }
}

#[tokio::test]
async fn uncorrected_engine_check_no_is_refused_through_every_loader() {
    let (_dir, seeded) = seed(Variant::Base).await;
    let (state, _app) = reopen(&seeded);
    let id = seeded.project_id.as_str();
    let latest = state.inspections().latest(id).unwrap();
    let no_rows: Vec<Held> = expected_held(Variant::Base)
        .into_iter()
        .filter(|(r, _, _)| *r == HoldReason::EngineCheckNoWithoutCorrection)
        .collect();
    assert_eq!(no_rows.len(), 1, "the fixture has one uncorrected No");
    let (_, path, line) = no_rows[0].clone();

    // Every loader the server has: the review routes' and the export's.
    let sealed = latest
        .report
        .clone()
        .seal_with_restored(&crate::decisions::restored_keys_of(
            &state.decisions.active(id),
        ));
    let loaders: Vec<(&str, ReviewedReport)> = vec![
        (
            "edits::routes::review_of",
            crate::edits::routes::review_of(&state, id, &latest).1,
        ),
        (
            "reviewed_for_export",
            crate::reviewed_for_export(&state, id, &sealed, &Default::default())
                .expect("the latest inspection has no cutoff"),
        ),
    ];
    for (name, reviewed) in &loaders {
        let panel = crate::release_gate::holds::gate_holds(reviewed);
        assert!(
            view_rows(&panel).contains(&(
                HoldReason::EngineCheckNoWithoutCorrection,
                path.clone(),
                line
            )),
            "{name}: the export panel lists the row the Engine Check said No to"
        );
        let refused = gate_refusals(reviewed).unwrap_or_else(|| {
            panic!("{name}: the gate let a package through with an uncorrected Engine Check No")
        });
        assert!(
            refused.contains(&(
                HoldReason::EngineCheckNoWithoutCorrection,
                path.clone(),
                line
            )),
            "{name}: the gate does not name the row: {refused:?}"
        );
    }

    // And no loader the list above does not know about: every place that applies the overlay in
    // production code is one of the two above or the definition, and attaches the evidence in
    // the same statement. A new loader that skips it fails here.
    let mut found = 0;
    for (file, text) in source_files() {
        // Every entry point: the plain one, the one that carries the reviewer's standards and the
        // one that carries the inspection's rules too. A new loader calling any of them must
        // attach the evidence.
        let calls = [
            "apply_overlay(",
            "apply_overlay_with_standards(",
            "apply_overlay_under_rules(",
        ]
        .into_iter()
        .flat_map(|needle| text.match_indices(needle).map(|(at, _)| at))
        .collect::<Vec<_>>();
        for at in calls {
            if text[..at].ends_with("fn ") || file == "report_export/overlay.rs" {
                continue;
            }
            found += 1;
            let statement = &text[at..];
            let statement = &statement[..statement.find(';').unwrap_or(statement.len())];
            assert!(
                statement.contains(".with_engine_check("),
                "{file} applies the overlay without attaching the Engine Check's evidence, so \
                 the release gate would pass an uncorrected No silently. Attach it, and add the \
                 loader to the list in this test."
            );
        }
    }
    assert_eq!(
        found,
        loaders.len(),
        "the loaders this test names are the ones in the source"
    );
}

#[tokio::test]
async fn the_seeded_run_has_one_place_where_two_rules_meet() {
    let (_dir, seeded) = seed(Variant::Base).await;
    let (state, _app) = reopen(&seeded);
    let latest = state.inspections().latest(&seeded.project_id).unwrap();
    let tree = latest.report.tree.as_ref().expect("a tree");
    assert_eq!(tree.places.len(), 1, "{:?}", tree.places);
    let place = &tree.places[0];
    assert_eq!(
        (place.path.as_str(), place.line),
        ("src/api/profile.rs", 33)
    );
    assert_eq!(place.rules, ["SEC-AUTHZ-4", "SEC-NO-HARDCODED-SECRETS-1"]);
    let carrier = latest
        .report
        .findings
        .iter()
        .find(|f| f.site_key == place.carrier)
        .unwrap();
    assert_eq!(
        carrier.rule_id, "SEC-AUTHZ-4",
        "the more severe row carries"
    );
}

/// #1005: the `clean-before-key-values` seed is the clean project with its inspection saved as a
/// build before #924 saved it. Every export refuses, offering the key-value check; the check, run
/// through the server's own route on the seeded clone, makes the record, and the export passes.
#[tokio::test]
async fn the_seed_before_key_values_refuses_until_the_check_makes_the_record() {
    let (_dir, seeded) = seed(Variant::CleanBeforeKeyValues).await;
    let (state, app) = reopen(&seeded);
    let report = state
        .get_last_scan(&seeded.project_id)
        .expect("an inspection");
    assert_eq!(
        report.ledger.key_values(),
        &crate::key_values::KeyValueRecord::SavedBeforeRecording
    );
    let log = format!(
        "/api/projects/{}/{}",
        seeded.project_id,
        camerata_api_types::package_paths::TRIAGE_LOG_FILE
    );
    let call = |method: &str, uri: &str| {
        Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("request")
    };
    let resp = app
        .clone()
        .oneshot(call("GET", &log))
        .await
        .expect("answer");
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let resp = app
        .clone()
        .oneshot(call(
            "POST",
            &format!("/api/projects/{}/key-value-check", seeded.project_id),
        ))
        .await
        .expect("answer");
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "the check of the seeded clone"
    );
    let resp = app.oneshot(call("GET", &log)).await.expect("answer");
    assert_eq!(resp.status(), StatusCode::OK, "the export after the check");
}
