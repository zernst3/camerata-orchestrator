//! #333 round 3: the place's head is ONE thing from the route to the gate.
//!
//! The head of a place is the first member, in the place's own order, with no closing ruling (the
//! stored carrier while it is open, else the one promoted row). The route checks a ruling against
//! the head as it stands when the ruling is made; the package records that same row as the
//! ruling's `carrier`; the gate reads the package. These tests go through the real route, the real
//! export and the real gate, so the three cannot disagree on which row heads a place.

use camerata_api_types::decisions::RulingScope;

use super::*;
use crate::release_gate::ReleaseError;

/// Three rules at one place: SEC-1 High (the stored carrier), SEC-2 Medium and SEC-3 Low.
fn three_rule_place() -> Vec<Finding> {
    let at = |rule: &str, severity: &str| {
        let mut f = row(rule, "src/place.rs", 9, "db.query(input)");
        f.severity = severity.to_string();
        f.detail = format!(
            "Title for {rule}{}The handler trusts the caller here.",
            crate::ai_audit::HEADLINE_SEP
        );
        f
    };
    vec![
        at("SEC-1", "high"),
        at("SEC-2", "medium"),
        at("SEC-3", "low"),
    ]
}

fn closing_place_req(place: &str, scope: RulingScope, except: Vec<String>) -> NewDecisionReq {
    let mut body = node_req(place, DecisionState::FalsePositive, "test fixture code");
    body.ruling_scope = Some(scope);
    body.except = except;
    body
}

/// The package the real export builds for the project as it is now, and what the release gate
/// says about the place rulings in it: `Ok(entries)` when the gate releases it.
fn released(
    state: &AppState,
    pid: &str,
    entry: &InspectionEntry,
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, Vec<String>> {
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, entry);
    let options = crate::report_export::ReportOptions {
        client_name: "Acme Client".to_string(),
        ..crate::report_export::ReportOptions::default()
    };
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let package = crate::release_gate::assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate".to_vec()),
    )
    .expect("the package assembles");
    match crate::release_gate::release(package) {
        Ok(zip) => Ok(crate::release_gate::read_zip_entries(&zip.bytes).expect("a zip")),
        Err(ReleaseError::Blocked(failure)) => Err(failure
            .report
            .checks
            .iter()
            .flat_map(|o| o.problems.iter().map(move |p| (o.check, p)))
            .map(|(check, p)| format!("[{}] {}: {}", check.label(), p.location, p.message))
            .chain(std::iter::once(failure.to_string()))
            .collect()),
        Err(other) => panic!("the package could not be built: {other}"),
    }
}

/// The blocker of the round 2 review: High SEC-1 is ruled out by name, then the whole place is
/// ruled on from the promoted Medium SEC-2. The route accepts it (the head the ruling was made at
/// is Medium, and it closes nothing rated High or Critical), so the package must record that head
/// as the ruling's carrier and the gate must release it. Before round 3 the package named the
/// stored High carrier and the gate refused a package the server had accepted.
///
/// A High row is a major problem (#1133): it needs a decision of its own, so a place ruling leaves
/// it out and the app writes "Only this rule here" on the row by name. The test rules it out the
/// same way.
#[tokio::test]
async fn a_whole_place_ruling_from_the_promoted_row_is_accepted_by_the_route_and_the_gate() {
    let (state, app, pid, entry, place) = place_project(three_rule_place());
    let (high, medium, low) = (
        key_of_rule(&entry, "SEC-1"),
        key_of_rule(&entry, "SEC-2"),
        key_of_rule(&entry, "SEC-3"),
    );
    assert_eq!(
        entry.report.tree.as_ref().unwrap().places[0].carrier,
        high,
        "the High rule heads the place first"
    );

    // While the High rule heads the place, a ruling on the whole place is refused...
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(&place, RulingScope::WholePlace, Vec::new()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    // ...a ruling on the High rule alone, made at the place, leaves it out for a decision of its
    // own and so writes nothing...
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(
            &place,
            RulingScope::ThisRule,
            vec![medium.clone(), low.clone()],
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "empty_node", "{value}");
    // ...and the High rule is ruled out by name, on its own row.
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        req(&high, DecisionState::FalsePositive, "test fixture code"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");

    // The promoted Medium row now heads the place: a ruling on the whole place is accepted.
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(&place, RulingScope::WholePlace, Vec::new()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to;
    covered.sort();
    let mut want = vec![medium.clone(), low.clone()];
    want.sort();
    assert_eq!(covered, want, "the High rule keeps its own ruling");

    // The real export names the head the ruling was made at, and the gate releases the package.
    let entries = released(&state, &pid, &entry).unwrap_or_else(|problems| {
        panic!("the gate refused what the route accepted: {problems:#?}")
    });
    let file: serde_json::Value = serde_json::from_slice(
        entries
            .get(camerata_api_types::package_paths::DECISIONS_JSON)
            .expect("json/decisions.json is in the package"),
    )
    .unwrap();
    let place_records: Vec<&serde_json::Value> = file["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["scope"] == "node")
        .collect();
    assert_eq!(place_records.len(), 1, "{place_records:#?}");
    assert_eq!(place_records[0]["ruling_scope"], "whole_place");
    assert_eq!(
        place_records[0]["carrier"],
        crate::report_export::site_id(&medium),
        "the whole-place ruling was made at the promoted Medium row"
    );
    let high_id = crate::report_export::site_id(&high);
    assert!(
        file["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["scope"] != "node" && r["site_id"] == high_id.as_str()),
        "the High row carries its own ruling: {file:#}"
    );
}

/// Owner ruling 2026-11-30: the refusal of a ruling on the whole place names the High or Critical
/// rule that stops it and says to decide each rule on its own, whether that rule heads the place
/// or is carried by it.
#[tokio::test]
async fn the_whole_place_refusal_names_the_high_or_critical_rule() {
    // The head is High.
    let (state, app, pid, _entry, place) = place_project(three_rule_place());
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(&place, RulingScope::WholePlace, Vec::new()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "whole_place_high_severity", "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(message.contains("SEC-1 (High)"), "{message}");
    assert!(!message.contains("SEC-2"), "{message}");
    assert!(message.contains("Decide each rule"), "{message}");

    // A carried rule is High; the head is Medium (a security rule ranks ahead of a hygiene rule
    // whatever their severities, so the Medium one heads the place). A High row is a major
    // problem (#1133): the ruling leaves it out for a decision of its own, as it leaves out a
    // carried Critical, so the ruling closes nothing rated High and the route accepts it.
    let mut rows = three_rule_place();
    rows[0].severity = "medium".to_string();
    rows[1].rule_id = "ARCH-API-VERSIONING-1".to_string();
    rows[1].severity = "high".to_string();
    let (state, app, pid, entry, place) = place_project(rows);
    assert_eq!(
        entry.report.tree.as_ref().unwrap().places[0].carrier,
        key_of_rule(&entry, "SEC-1"),
        "the Medium security rule heads the place"
    );
    let carried_high = key_of_rule(&entry, "ARCH-API-VERSIONING-1");
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(&place, RulingScope::WholePlace, Vec::new()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert!(
        !done.decision.applies_to.contains(&carried_high),
        "the carried High rule is left for its own decision: {:?}",
        done.decision.applies_to
    );
    assert!(
        done.decision.except.contains(&carried_high),
        "the record names it as left out: {:?}",
        done.decision.except
    );
}

/// Review round 2, item 2: "apply to kept" applies a group decision to the rows the reviewer had
/// decided on their own. A closing ruling at a place is about the rules it names, so it is never
/// applied that way: a ruling on SEC-1 by name must not close SEC-2 under SEC-1's ruling, and a
/// ruling on the whole place must not close a rule the reviewer decided on its own. Refused,
/// nothing written, and the tree offers no such apply. The rule decided on its own row is Medium:
/// a High row is a major problem (#1133), which a place ruling always leaves out for its own
/// decision, so it is never among the rows kept with their own decision.
#[tokio::test]
async fn apply_to_kept_is_refused_for_a_closing_place_ruling() {
    for scope in [RulingScope::ThisRule, RulingScope::WholePlace] {
        let mut rows = three_rule_place();
        rows[0].severity = "medium".to_string();
        rows[1].rule_id = "ARCH-API-VERSIONING-1".to_string();
        rows[1].severity = "medium".to_string();
        let (state, app, pid, entry, place) = place_project(rows);
        let (carrier, own, low) = (
            key_of_rule(&entry, "SEC-1"),
            key_of_rule(&entry, "ARCH-API-VERSIONING-1"),
            key_of_rule(&entry, "SEC-3"),
        );
        // The Medium rule is decided on its own row first.
        let (status, value) = post_decision(
            &state,
            &app,
            &pid,
            req(&own, DecisionState::Confirmed, "the reach is real"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
        let except = match scope {
            RulingScope::ThisRule => vec![own.clone(), low.clone()],
            RulingScope::WholePlace => Vec::new(),
        };
        let (status, value) =
            post_decision(&state, &app, &pid, closing_place_req(&place, scope, except)).await;
        assert_eq!(status, StatusCode::OK, "{scope:?}: {value}");
        let done: DecisionRecorded = serde_json::from_value(value).unwrap();
        assert_eq!(done.decision.kept_own, vec![own.clone()], "{scope:?}");
        assert!(done.decision.applies_to.contains(&carrier));

        // The tree offers no apply for it.
        let node = state
            .decisions
            .active(&pid)
            .into_iter()
            .find(|d| d.id == done.decision.id)
            .unwrap();
        assert!(
            camerata_api_types::decisions::kept_own_applicable(
                &state.decisions.active(&pid),
                &node
            )
            .is_empty(),
            "{scope:?}: nothing is offered"
        );

        let (status, value) = call(
            &app,
            "POST",
            &format!(
                "/api/projects/{pid}/decisions/{}/apply-to-kept",
                done.decision.id
            ),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{scope:?}: {value}");
        assert_eq!(value["code"], "closing_place_ruling", "{value}");
        let live = camerata_api_types::decisions::effective_by_key(&state.decisions.active(&pid))
            .get(own.as_str())
            .map(|d| d.state.clone());
        assert_eq!(
            live,
            Some(DecisionState::Confirmed),
            "{scope:?}: the rule keeps its own decision"
        );
    }
}

/// Review round 2, item 3, through the real export: an Ignored carrier ruled out by name no longer
/// heads its place in the package. The open rule is carried by nothing, and the workbook's All
/// problems sheet stands for the place with it, as the app's promoted row does. The gate releases
/// the package.
#[tokio::test]
async fn an_ignored_carrier_ruled_out_by_name_hands_the_place_to_the_next_rule_in_the_package() {
    let mut rows = three_rule_place();
    rows.remove(0);
    let (state, app, pid, entry, place) = place_project(rows);
    let (head, next) = (key_of_rule(&entry, "SEC-2"), key_of_rule(&entry, "SEC-3"));
    assert_eq!(entry.report.tree.as_ref().unwrap().places[0].carrier, head);
    let mut body = node_req(&place, DecisionState::Ignored, "accepted for this release");
    body.ruling_scope = Some(RulingScope::ThisRule);
    body.except = vec![next.clone()];
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let entries = released(&state, &pid, &entry)
        .unwrap_or_else(|problems| panic!("the gate refused the package: {problems:#?}"));
    let findings: serde_json::Value =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::INSPECTION_JSON])
            .unwrap();
    let carried_by = |key: &str| {
        let id = crate::report_export::site_id(key);
        findings["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["site_id"] == id.as_str())
            .map(|r| r["carried_by"].as_str().unwrap_or_default().to_string())
            .unwrap_or_else(|| panic!("no row {id}"))
    };
    assert_eq!(carried_by(&next), "", "the open rule heads the place");
    assert_eq!(carried_by(&head), "", "the Ignored rule carries nothing");

    let stem = crate::release_gate::package_stem(&entries).expect("a stem");
    let xlsx = &entries[&camerata_api_types::package_paths::workbook_name(&stem)];
    let grid =
        crate::release_gate::xlsx_sheet_grid(xlsx, crate::xlsx_export::vocabulary::ALL_PROBLEMS)
            .expect("the All problems sheet");
    let col = grid[0]
        .iter()
        .position(|c| c == crate::xlsx_export::vocabulary::H_ROW_ID)
        .expect("a place id column");
    let shown: Vec<&str> = grid
        .iter()
        .skip(1)
        .filter_map(|r| r.get(col))
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    assert_eq!(
        shown,
        vec![crate::report_export::site_id(&next).as_str()],
        "the place's one row is the open rule's"
    );
}

/// Review round 3, minor 2: the head of a place is Critical, so the gate holds it for its own
/// decision and a place decision leaves it out. "Only this rule here" is then written on that row
/// by name, as a site decision with `this_rule`. The route accepts it, and the gate no longer
/// holds the row: the held head's own ruling is the decision its hold needs.
#[tokio::test]
async fn a_by_name_ruling_on_a_held_head_is_accepted_by_the_route_and_clears_the_hold() {
    let mut rows = three_rule_place();
    rows[0].severity = "critical".to_string();
    let (state, app, pid, entry, _place) = place_project(rows);
    let head = key_of_rule(&entry, "SEC-1");
    assert_eq!(entry.report.tree.as_ref().unwrap().places[0].carrier, head);

    // Before the ruling the gate holds the Critical head for a decision of its own.
    let problems = released(&state, &pid, &entry).expect_err("the Critical head is held");
    assert!(
        problems
            .iter()
            .any(|p| p.to_lowercase().contains("critical")),
        "{problems:#?}"
    );

    let mut body = req(&head, DecisionState::FalsePositive, "test fixture code");
    body.ruling_scope = Some(RulingScope::ThisRule);
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.key, head);
    assert_eq!(done.decision.ruling_scope, Some(RulingScope::ThisRule));

    let released_ok = released(&state, &pid, &entry);
    assert!(
        released_ok.is_ok(),
        "the by-name ruling must clear the hold: {:#?}",
        released_ok.err()
    );
}

/// A place of three scan rules with a reviewer-added SEC-9 at the same line: the app, the
/// project, the entry, the place and the keys of the scan rows and of the added row.
fn place_with_an_added_finding() -> (
    AppState,
    axum::Router,
    String,
    InspectionEntry,
    String,
    Vec<String>,
    String,
) {
    let (state, app, pid, entry, place) = place_project(three_rule_place());
    let scan_keys = vec![
        key_of_rule(&entry, "SEC-1"),
        key_of_rule(&entry, "SEC-2"),
        key_of_rule(&entry, "SEC-3"),
    ];
    let mut added = row("SEC-9", "src/place.rs", 9, "db.query(input)");
    added.severity = "low".to_string();
    added.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    added.site_key = "added-at-the-place".to_string();
    state
        .edits
        .add_finding(
            &pid,
            crate::edits::AddedFinding {
                finding: added,
                reason: "the scan missed it".to_string(),
                by: "zach".to_string(),
                at: NOW.to_string(),
                run_id: entry.id.clone(),
            },
        )
        .expect("the finding is added");
    let (_, reviewed) = crate::edits::routes::review_of(&state, &pid, &entry);
    let added_key = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.rule_id == "SEC-9")
        .expect("the added row is in the reviewed report")
        .site_key
        .clone();
    (state, app, pid, entry, place, scan_keys, added_key)
}

/// #1215: a rule the reviewer added at a place is a member of that place for a decision made
/// there. The place record is written over the added row, even when the scan's own rows at the
/// place are all left out (the head held and ruled on by name, the other kept as its own).
#[tokio::test]
async fn a_place_decision_writes_its_record_over_a_reviewer_added_finding() {
    let (state, app, pid, entry, place, scan_keys, added_key) = place_with_an_added_finding();
    let (_, reviewed) = crate::edits::routes::review_of(&state, &pid, &entry);
    assert!(
        reviewed
            .report()
            .tree
            .as_ref()
            .unwrap()
            .batch_members(&place)
            .contains(&added_key),
        "the reviewed place holds the added row"
    );

    // Confirmed with every scan row at the place left out: only the added row is written.
    let mut body = node_req(&place, DecisionState::Confirmed, "the added rule is real");
    body.except = scan_keys;
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![added_key]);
    assert_eq!(done.inherited_count, 1);
}

/// #1215, the export: a decision on a place holding a reviewer-added finding still exports. The
/// package carries the place record and the added row's own record, names no site the reviewed
/// report lacks, and the release gate passes it.
#[tokio::test]
async fn a_place_decision_over_an_added_finding_exports_and_passes_the_gate() {
    let (state, app, pid, entry, place, _scan_keys, added_key) = place_with_an_added_finding();
    // Every scan row is ruled on by name first (so none is held or open), then the place
    // decision covers the added row alone.
    for rule in ["SEC-1", "SEC-2", "SEC-3"] {
        let key = key_of_rule(&entry, rule);
        let (status, value) = post_decision(
            &state,
            &app,
            &pid,
            req(&key, DecisionState::Confirmed, "reviewed by hand"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
    }
    let mut body = node_req(&place, DecisionState::Confirmed, "the added rule is real");
    body.except = ["SEC-1", "SEC-2", "SEC-3"]
        .iter()
        .map(|r| key_of_rule(&entry, r))
        .collect();
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![added_key.clone()]);

    let entries = released(&state, &pid, &entry)
        .unwrap_or_else(|problems| panic!("the gate refused the package: {problems:#?}"));
    let file: serde_json::Value = serde_json::from_slice(
        entries
            .get(camerata_api_types::package_paths::DECISIONS_JSON)
            .expect("json/decisions.json is in the package"),
    )
    .unwrap();
    let records = file["decisions"].as_array().expect("decisions");
    // The package names sites by their exported id, not the store's key. The place record covers
    // exactly one site, the added row's, and that site holds its own record under the place's.
    let place_record = records
        .iter()
        .find(|d| d["scope"] == "node" && d["node_id"] == place.as_str())
        .unwrap_or_else(|| panic!("the place record is exported: {file}"));
    let covered = place_record["applies_to"].as_array().unwrap();
    assert_eq!(covered.len(), 1, "{file}");
    assert!(
        records.iter().any(|d| d["scope"] == "site"
            && d["site_id"] == covered[0]
            && d["inherited_from"] == place_record["id"]),
        "the added row's own record is exported: {file}"
    );
    // Three by-name records, the place record and the added row's: nothing else, so no record
    // names a site the reviewed report lacks.
    assert_eq!(records.len(), 5, "{file}");
}

/// Third look at #1713, Later 2. The first rule of a place is ruled out by name, so the next one
/// heads it and nothing lists the first any more. A decision on the place still offers **Apply to
/// them too** for it, so the page says how severe every member is, and takes it back with the
/// decision.
#[tokio::test]
async fn the_page_says_how_severe_a_member_is_that_nothing_carries_any_more() {
    let mut rows = three_rule_place();
    rows[0].severity = "medium".to_string();
    let (state, app, pid, entry, place) = place_project(rows);
    let out = key_of_rule(&entry, "SEC-1");
    let by_name = req(&out, DecisionState::FalsePositive, "test fixture code");
    let (status, value) = post_decision(&state, &app, &pid, by_name).await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let node = &entry.report.findings[1].group_path[2];
    let uri = format!("/api/projects/{pid}/review/sites?node={node}");
    let (_, page) = call_unfilled(&app, "GET", &uri, None).await;
    let all: Vec<camerata_api_types::review_view::SiteRow> =
        serde_json::from_value(page["rows"].clone()).unwrap();
    let head = all.iter().find(|r| !r.carries.is_empty()).expect("a head");
    assert!(
        head.site_key != out && head.carries.iter().all(|c| c.site_key != out),
        "{page}"
    );
    let shown = |key: &str| {
        let member = head.place_members.iter().find(|m| m.key == key);
        member.expect("a member").severity.clone()
    };
    for f in &entry.report.findings {
        assert_eq!(shown(&f.site_key), f.severity, "{}", f.rule_id);
    }

    let mut body = node_req(&place, DecisionState::Confirmed, "the others are real");
    body.seen_members = Some(head.place_members.clone());
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["kept"][0]["key"], out.as_str(), "offered: {value}");
}

#[path = "added_finding_guard_tests.rs"]
mod added_finding_guard_tests;
