//! #1215 round 2: a node decision reads the reviewed tree, so the screen's list of members is part
//! of the request. These tests go through the real routes, the real export and the real gate.
//!
//! * the apply-to-kept route reads the same tree as the decision route for "was this Fix split";
//! * the stale-view guard: a member the screen never showed is refused, nothing is written;
//! * a place that exists only in the reviewed tree is decided, exported and released;
//! * a closing ruling over a reviewer-added finding: the route's head, the exported carrier and
//!   the gate agree, and a whole-place ruling over an added High row is refused;
//! * a node made by a split is decided and undone, and a sealed-only node a split removed is not
//!   decidable.

use camerata_api_types::decisions::RulingScope;

use super::*;

/// Add a finding as the reviewer would, at `path:line` with `rule` rated `severity`; the key the
/// reviewed report gives it.
fn add_finding(
    state: &AppState,
    pid: &str,
    entry: &InspectionEntry,
    rule: &str,
    severity: &str,
    line: usize,
) -> String {
    let mut added = row(rule, "src/place.rs", line, "db.query(input)");
    added.severity = severity.to_string();
    added.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    added.site_key = format!("added-{rule}");
    state
        .edits
        .add_finding(
            pid,
            crate::edits::AddedFinding {
                finding: added,
                reason: "the scan missed it".to_string(),
                by: "zach".to_string(),
                at: NOW.to_string(),
                run_id: entry.id.clone(),
            },
        )
        .expect("the finding is added");
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, entry);
    reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.rule_id == rule)
        .expect("the added row is in the reviewed report")
        .site_key
        .clone()
}

/// The records a package holds, as (scope, the node id or the site id) pairs: the exact set a
/// test names, so a record beyond the expected ones fails it.
fn record_set(file: &serde_json::Value) -> std::collections::BTreeSet<(String, String)> {
    file["decisions"]
        .as_array()
        .expect("decisions")
        .iter()
        .map(|d| {
            let scope = d["scope"].as_str().unwrap_or_default().to_string();
            let id = if scope == "node" {
                d["node_id"].as_str().unwrap_or_default()
            } else {
                d["site_id"].as_str().unwrap_or_default()
            };
            (scope, id.to_string())
        })
        .collect()
}

/// The place node of the reviewed tree that holds `key`.
fn reviewed_place_of(
    state: &AppState,
    pid: &str,
    entry: &InspectionEntry,
    key: &str,
) -> crate::review_tree::PlaceNode {
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, entry);
    reviewed
        .report()
        .tree
        .as_ref()
        .expect("a tree")
        .places
        .iter()
        .find(|p| p.members.iter().any(|m| m == key))
        .cloned()
        .expect("the reviewed tree has a place holding the row")
}

/// `json/decisions.json` of a released package.
fn decisions_file(entries: &std::collections::BTreeMap<String, Vec<u8>>) -> serde_json::Value {
    serde_json::from_slice(
        entries
            .get(camerata_api_types::package_paths::DECISIONS_JSON)
            .expect("json/decisions.json is in the package"),
    )
    .unwrap()
}

// ── apply to kept reads the reviewed tree ───────────────────────────────────────────────────

/// A Fix that holds web rows only, until the reviewer adds a finding in the api repository at the
/// same rule: the sealed tree keeps one plain Fix, and the tree the screens show splits it into
/// one Fix for each repository (the Fix now spans two). Returns the app, the project, the entry,
/// the former Fix's node id, the web row decided on its own and the web row the decision covers.
async fn fix_that_a_reviewer_added_row_splits() -> (
    AppState,
    axum::Router,
    String,
    InspectionEntry,
    String,
    String,
    String,
) {
    let state = AppState::new(std::sync::Arc::new(
        camerata_worktracker::InMemoryStoryStore::new(),
    ));
    let project = state
        .projects
        .create("Acme", vec!["acme/web".to_string(), "acme/api".to_string()])
        .expect("project");
    let pid = project.id;
    let app = router(state.clone());
    let at = |repo: &str, path: &str, line: usize| {
        let mut f = row("SEC-1", path, line, "let a = secret();");
        f.repo = repo.to_string();
        f
    };
    let mut report = report_of(vec![
        at("acme/web", "src/a.rs", 1),
        at("acme/web", "src/b.rs", 2),
    ]);
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(&pid, report, InspectionKind::Full),
        ))
        .unwrap();
    let sealed = entry.report.tree.as_ref().unwrap();
    assert_eq!(
        sealed.fixes.len(),
        1,
        "one Fix over web: {:?}",
        sealed.fixes
    );
    let node = sealed.fixes[0].node_id();
    let key_in = |path: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    let (alone, covered) = (key_in("src/a.rs"), key_in("src/b.rs"));
    // One web row decided on its own, then the Fix decided: it covers the other row and keeps
    // that one.
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        req(&alone, DecisionState::Ignored, "accepted risk"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let mut body = node_req(&node, DecisionState::Confirmed, "the change is real");
    body.seen_members = Some(reviewed_seen_members(&state, &pid, &node));
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    (state, app, pid, entry, node, alone, covered)
}

/// A Fix decision's "apply to the rows that kept their own" answers `fix_was_split` for a Fix the
/// screens show split by repository, exactly as the decision route does, and acts on one
/// repository's rows only when that repository's Fix is named. Here the split comes from a row the
/// reviewer added in a second repository, so the sealed tree still shows one plain Fix. Before
/// #1215 round 2 the route read the sealed tree and applied the decision to every repository.
#[tokio::test]
async fn apply_to_kept_on_a_pre_split_fix_record_is_refused_fix_was_split() {
    let (state, app, pid, entry, node, alone, _covered) =
        fix_that_a_reviewer_added_row_splits().await;
    // A finding the reviewer adds in the api repository joins the Fix, which now spans two.
    let mut added = row("SEC-1", "src/a.rs", 1, "let a = secret();");
    added.repo = "acme/api".to_string();
    added.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    added.site_key = "added-in-api".to_string();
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
    assert!(
        !entry.report.tree.as_ref().unwrap().is_split_origin(&node),
        "the sealed tree was never split"
    );
    let (_, reviewed) = crate::edits::routes::review_of(&state, &pid, &entry);
    let shown = reviewed.report().tree.as_ref().unwrap();
    assert!(
        shown.is_split_origin(&node),
        "the screens show one Fix per repository: {:?}",
        shown.fixes
    );

    let record = state
        .decisions
        .active(&pid)
        .into_iter()
        .find(|d| d.scope == Scope::Node(node.clone()))
        .expect("the Fix record");
    let uri = format!("/api/projects/{pid}/decisions/{}/apply-to-kept", record.id);
    let own_state = |key: &str| {
        camerata_api_types::decisions::effective_by_key(&state.decisions.active(&pid))
            .get(key)
            .map(|d| d.state.clone())
    };

    // No Fix named: refused, nothing changes.
    let (status, value) = call(&app, "POST", &uri, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
    assert_eq!(value["code"], "fix_was_split", "{value}");
    assert_eq!(own_state(&alone), Some(DecisionState::Ignored));

    // The web repository's Fix named: its row changes.
    let web_fix = shown
        .fixes
        .iter()
        .find(|f| f.repo == "acme/web")
        .expect("web's Fix");
    let (status, value) = call(
        &app,
        "POST",
        &uri,
        Some(serde_json::json!({ "fix": web_fix.node_id() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(own_state(&alone), Some(DecisionState::Confirmed));
    assert_eq!(
        own_state("added-in-api"),
        None,
        "the other repository's row is not touched"
    );
}

// ── the stale-view guard ──────────────────────────────────────────────────────────────────

/// A finding the reviewer added after the screen read the place is a member the screen never
/// showed: the decision is refused with a 409, nothing is written, and the message says how many
/// rows were added.
#[tokio::test]
async fn a_finding_added_between_the_read_and_the_commit_is_refused_members_changed() {
    let (state, app, pid, entry, place) = place_project(three_rule_place());
    // The screen reads the place: three rows.
    let seen = reviewed_seen_members(&state, &pid, &place);
    assert_eq!(seen.len(), 3);
    // Another tab adds a finding at the place.
    add_finding(&state, &pid, &entry, "SEC-9", "low", 9);

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "members_changed", "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("This place changed since you opened it: 1 row added."),
        "{message}"
    );
    assert!(
        camerata_api_types::decisions::is_members_changed(message),
        "the app recognises it: {message}"
    );
    assert!(
        state.decisions.active(&pid).is_empty(),
        "nothing is written"
    );

    // Looking again (the list as the screen would now read it) writes.
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(reviewed_seen_members(&state, &pid, &place));
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
}

/// A list that matches the server's members writes. A list that also names a member the server no
/// longer has (a row that has since gone) is fine: it can only make the decision cover less.
#[tokio::test]
async fn matching_member_lists_write_and_an_extra_entry_is_harmless() {
    let (state, app, pid, _entry, place) = place_project(three_rule_place());
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    let mut seen = reviewed_seen_members(&state, &pid, &place);
    body.seen_members = Some(seen.clone());
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    // SEC-1 is High, so the place decision leaves it for its own decision (#1133).
    assert_eq!(done.decision.applies_to.len(), 2);

    // Another place decision, with a key the server lacks in the list.
    let (state, app, pid, _entry, place) = place_project(three_rule_place());
    seen.push(SeenMember::undecided("a-row-that-is-gone", false));
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(
        done.decision.applies_to.len(),
        2,
        "the extra entry covers nothing"
    );
    assert!(!state.decisions.active(&pid).is_empty());
}

/// A row whose hold changed between the screen's read and the commit keeps its key, so the
/// member list alone cannot see it: the held flag is compared too. The held critical row is
/// ruled on by name in another tab, so it is no longer held when the place decision arrives.
#[tokio::test]
async fn a_hold_change_between_read_and_commit_is_refused() {
    let (state, app, pid, _entry, place) = place_project(place_rows_rated("critical", "low"));
    let seen = reviewed_seen_members(&state, &pid, &place);
    let held = seen
        .iter()
        .find(|m| m.held)
        .expect("the critical row is held on the screen");
    let held_key = held.key.clone();
    // Another tab rules on the held row by name, so it is no longer held.
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&held_key, DecisionState::Confirmed, "the query is real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let written = state.decisions.active(&pid).len();

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "decision_changed", "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message
            .contains("This place changed since you opened it. Decided elsewhere after you looked: src/place.rs:9 is Confirmed now. That stands"),
        "{message}"
    );
    assert!(
        camerata_api_types::decisions::is_members_changed(message),
        "the app recognises it: {message}"
    );
    assert_eq!(
        state.decisions.active(&pid).len(),
        written,
        "the refused place decision wrote nothing"
    );
}

/// The twin of the refusal: when no hold changed, the same list with the same held flags writes
/// the place decision, leaving the still-held row out as the server does.
#[tokio::test]
async fn unchanged_holds_write() {
    let (state, app, pid, _entry, place) = place_project(place_rows_rated("critical", "low"));
    let seen = reviewed_seen_members(&state, &pid, &place);
    assert!(seen.iter().any(|m| m.held), "one row is held: {seen:?}");
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(
        done.decision.applies_to.len(),
        1,
        "the unheld row is written and the held row left out"
    );
}

/// A held head's own ruling by name is posted by the same commit before the place record (#1200,
/// #1207), so the hold it clears is not a change another tab made. The place record carries the
/// plan's pre-commit seen list, with the head still shown held, and writes.
#[tokio::test]
async fn a_head_ruled_by_name_in_the_same_commit_is_not_a_hold_change() {
    let (state, app, pid, entry, place) = place_project(place_rows_rated("critical", "low"));
    let head = key_of_rule(&entry, "SEC-1");
    let carried = key_of_rule(&entry, "SEC-2");
    let seen = reviewed_seen_members(&state, &pid, &place);
    assert!(
        seen.iter().any(|m| m.key == head && m.held),
        "the head is held on the screen: {seen:?}"
    );

    // The app posts the head's ruling by name first, with the state, reason and run the
    // reviewer chose, then the place record with the screen's pre-commit seen list.
    let mut head_req = req(&head, DecisionState::Confirmed, "reviewed the place");
    head_req.run_id = "run-from-the-screen".to_string();
    let (status, value) = post_decision_raw(&app, &pid, head_req).await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.run_id = "run-from-the-screen".to_string();
    body.except = vec![head.clone()];
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![carried]);
    assert_eq!(done.decision.except, vec![head]);
}

/// The same-commit acceptance also holds when the ruled head was promoted after the stored
/// carrier was closed earlier: the head before the commit's own write is the promoted row.
#[tokio::test]
async fn a_promoted_head_ruled_by_name_in_the_same_commit_is_not_a_hold_change() {
    let (state, app, pid, entry, place) = place_project(held_head_held_member_and_open_rule());
    let carrier = key_of_rule(&entry, "SEC-1");
    let head = key_of_rule(&entry, "SEC-2");
    let open = key_of_rule(&entry, "SEC-3");
    // An earlier ruling closes the stored carrier, so SEC-2 is the promoted head.
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&carrier, DecisionState::FalsePositive, "test fixture code"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let seen = reviewed_seen_members(&state, &pid, &place);
    assert!(
        seen.iter().any(|m| m.key == head && m.held),
        "the promoted head is held on the screen: {seen:?}"
    );

    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&head, DecisionState::Confirmed, "reviewed the place"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.except = vec![head.clone()];
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![open]);
    assert!(done.decision.except.contains(&head), "{done:?}");
    assert!(done.decision.except.contains(&carrier), "{done:?}");
}

/// The same-commit acceptance holds for a whole-place closing ruling (#1207), whose head write
/// closes the head before the place record arrives.
#[tokio::test]
async fn a_whole_place_closing_ruling_on_a_held_head_is_not_a_hold_change() {
    let mut rows = place_rows_rated("medium", "low");
    rows[0].captures.insert(
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found near the cited line".to_string(),
    );
    let (state, app, pid, entry, place) = place_project(rows);
    let head = key_of_rule(&entry, "SEC-1");
    let carried = key_of_rule(&entry, "SEC-2");
    let seen = reviewed_seen_members(&state, &pid, &place);
    assert!(
        seen.iter().any(|m| m.key == head && m.held),
        "the head is held on the screen: {seen:?}"
    );

    // The app posts the head's ruling by name first (a this_rule site decision), then the
    // whole-place record with the screen's pre-commit seen list.
    let mut head_req = req(&head, DecisionState::FalsePositive, "test fixture code");
    head_req.run_id = entry.id.clone();
    let (status, value) = post_decision_raw(&app, &pid, head_req).await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let mut body = node_req(&place, DecisionState::FalsePositive, "test fixture code");
    body.run_id = entry.id.clone();
    body.ruling_scope = Some(RulingScope::WholePlace);
    body.except = vec![head.clone()];
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![carried]);
    assert_eq!(done.decision.except, vec![head]);
    assert_eq!(done.decision.ruling_scope, Some(RulingScope::WholePlace));
}

/// A head's ruling by name does not excuse the head's cleared hold when the place record does not
/// leave the head out: the place record would cover a row the screen showed held.
#[tokio::test]
async fn a_head_ruling_by_name_does_not_excuse_the_head_when_the_place_record_covers_it() {
    let (state, app, pid, entry, place) = place_project(place_rows_rated("critical", "low"));
    let head = key_of_rule(&entry, "SEC-1");
    let seen = reviewed_seen_members(&state, &pid, &place);
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&head, DecisionState::Confirmed, "reviewed the place"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let written = state.decisions.active(&pid).len();

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "decision_changed", "{value}");
    assert_eq!(
        state.decisions.active(&pid).len(),
        written,
        "the refused place decision wrote nothing"
    );
}

/// A place of three rules: a held Critical head (SEC-1), a held Critical member beside it
/// (SEC-2) and an open Low rule (SEC-3) the place record writes.
fn held_head_held_member_and_open_rule() -> Vec<Finding> {
    let mut head = row("SEC-1", "src/place.rs", 9, "db.query(input)");
    head.severity = "critical".to_string();
    let mut other = row("SEC-2", "src/place.rs", 9, "db.query(input)");
    other.severity = "critical".to_string();
    other.detail = format!(
        "Another title{}Another reading of the same line.",
        crate::ai_audit::HEADLINE_SEP
    );
    let mut open = row("SEC-3", "src/place.rs", 9, "db.query(input)");
    open.severity = "low".to_string();
    open.detail = format!(
        "Third title{}Third reading of the same line.",
        crate::ai_audit::HEADLINE_SEP
    );
    vec![head, other, open]
}

/// The twin of the same-commit acceptance: another tab's hold change on a member beside the
/// held head is still refused, even though the commit's own head-by-name write clears the head.
#[tokio::test]
async fn another_tabs_hold_change_beside_the_commits_own_head_write_is_still_refused() {
    let (state, app, pid, entry, place) = place_project(held_head_held_member_and_open_rule());
    let head = key_of_rule(&entry, "SEC-1");
    let other = key_of_rule(&entry, "SEC-2");
    let open = key_of_rule(&entry, "SEC-3");
    let seen = reviewed_seen_members(&state, &pid, &place);
    assert_eq!(
        seen.iter().filter(|m| m.held).count(),
        2,
        "the head and the other critical row are held: {seen:?}"
    );

    // Another tab rules on the second held row by name, so it is no longer held.
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&other, DecisionState::Confirmed, "the query is real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    // The commit writes its own head's ruling by name with the reviewer's reason.
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&head, DecisionState::Confirmed, "reviewed the place"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let written = state.decisions.active(&pid).len();

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.except = vec![head, other];
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "decision_changed", "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message
            .contains("This place changed since you opened it. Decided elsewhere after you looked: src/place.rs:9 is Confirmed now. That stands"),
        "{message}"
    );
    assert_eq!(
        state.decisions.active(&pid).len(),
        written,
        "the refused place decision wrote nothing"
    );
    assert!(
        state.decisions.active(&pid).iter().all(|d| d.key != open),
        "the open rule was not written"
    );
}

/// Another tab's ruling on a non-head member is refused even when it carries the same state and
/// reason as the commit: only the place's head can be the commit's own by-name write.
#[tokio::test]
async fn another_tabs_same_reason_ruling_on_a_non_head_member_is_still_refused() {
    let (state, app, pid, entry, place) = place_project(held_head_held_member_and_open_rule());
    let head = key_of_rule(&entry, "SEC-1");
    let other = key_of_rule(&entry, "SEC-2");
    let seen = reviewed_seen_members(&state, &pid, &place);
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&other, DecisionState::Confirmed, "reviewed the place"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&head, DecisionState::Confirmed, "reviewed the place"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let written = state.decisions.active(&pid).len();

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.except = vec![head, other];
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "decision_changed", "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message
            .contains("This place changed since you opened it. Decided elsewhere after you looked: src/place.rs:9 is Confirmed now. That stands"),
        "{message}"
    );
    assert_eq!(
        state.decisions.active(&pid).len(),
        written,
        "the refused place decision wrote nothing"
    );
}

/// A hold cleared by another tab's severity edit, with no decision on the row, is still refused:
/// only a direct site decision written by this commit explains a cleared hold.
#[tokio::test]
async fn a_hold_change_by_an_edit_between_read_and_commit_is_refused() {
    let (state, app, pid, entry, place) = place_project(place_rows_rated("critical", "low"));
    let seen = reviewed_seen_members(&state, &pid, &place);
    let held_key = seen
        .iter()
        .find(|m| m.held)
        .expect("the critical row is held")
        .key
        .clone();
    let finding = entry
        .report
        .findings
        .iter()
        .find(|f| f.site_key == held_key)
        .expect("the held row");
    state
        .edits
        .record_edit(
            &pid,
            crate::edits::EditDraft {
                key: held_key,
                field: crate::edits::EditField::Severity,
                old: finding.severity.clone(),
                new: "low".to_string(),
                reason: "the reach was misread".to_string(),
                by: "auditor".to_string(),
                run_id: String::new(),
                fingerprint: camerata_api_types::fingerprint::fingerprint(
                    &finding.rule_id,
                    &finding.snippet,
                ),
            },
            crate::edits::EditCtx {
                run_id: &entry.id,
                now: NOW,
            },
        )
        .expect("the severity edit is recorded");

    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "members_changed", "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message
            .contains("This place changed since you opened it: the held state of 1 row changed."),
        "{message}"
    );
    assert!(state.decisions.active(&pid).is_empty());
}

/// Two rows whose holds changed since the read are both counted in the refusal message.
#[tokio::test]
async fn a_two_row_hold_change_is_refused_naming_both() {
    let (state, app, pid, _entry, place) = place_project(place_rows_rated("critical", "critical"));
    let seen = reviewed_seen_members(&state, &pid, &place);
    let held: Vec<String> = seen
        .iter()
        .filter(|m| m.held)
        .map(|m| m.key.clone())
        .collect();
    assert_eq!(held.len(), 2, "both rows are held: {seen:?}");
    for key in &held {
        let (status, value) = post_decision_raw(
            &app,
            &pid,
            req(key, DecisionState::Confirmed, "the query is real"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
    }
    let written = state.decisions.active(&pid).len();
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message
            .contains("This place changed since you opened it. Decided elsewhere after you looked: src/place.rs:9 is Confirmed now. That stands"),
        "{message}"
    );
    assert_eq!(
        state.decisions.active(&pid).len(),
        written,
        "the refused place decision wrote nothing"
    );
}

/// A hold change on a rule group is refused with the group's name in the message.
#[tokio::test]
async fn a_hold_change_on_a_rule_group_names_the_group() {
    let (state, app, pid) = app_with_project();
    let mut first = row("SEC-1", "src/a.rs", 10, "let a = secret_a();");
    first.severity = "critical".to_string();
    let second = row("SEC-1", "src/b.rs", 20, "let b = secret_b();");
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(vec![first, second]),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let node = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == crate::review_tree::NodeLevel::Rule)
        .expect("a rule node")
        .id
        .clone();
    let seen = reviewed_seen_members(&state, &pid, &node);
    let held_key = seen
        .iter()
        .find(|m| m.held)
        .expect("the critical row is held")
        .key
        .clone();
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&held_key, DecisionState::Confirmed, "the query is real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let mut body = node_req(&node, DecisionState::Confirmed, "reviewed the group");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message
            .contains("This group changed since you opened it. Decided elsewhere after you looked: src/a.rs:10 is Confirmed now. That stands"),
        "{message}"
    );
}

/// A hold change on a Fix is refused with the Fix's name in the message.
#[tokio::test]
async fn a_hold_change_on_a_fix_names_the_fix() {
    let (state, app, pid) = app_with_project();
    let mut first = row("SEC-1", "src/a.rs", 10, "let a = secret_a();");
    first.severity = "critical".to_string();
    let second = row("SEC-1", "src/b.rs", 20, "let b = secret_b();");
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(vec![first, second]),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let fix = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .fixes
        .first()
        .expect("one Fix")
        .node_id();
    let seen = reviewed_seen_members(&state, &pid, &fix);
    let held_key = seen
        .iter()
        .find(|m| m.held)
        .expect("the critical row is held")
        .key
        .clone();
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&held_key, DecisionState::Confirmed, "the query is real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let mut body = node_req(&fix, DecisionState::Confirmed, "reviewed the Fix");
    body.seen_members = Some(seen);
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    let message = value["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("This Fix changed since you opened it. Decided elsewhere after you looked: src/a.rs:10 is Confirmed now. That stands"),
        "{message}"
    );
}

/// The review route's place_members carries each member's held flag, so the screen can send it
/// back with the decision.
#[tokio::test]
async fn the_review_sites_page_carries_each_place_members_held_flag() {
    let (_state, app, pid, entry, _place) = place_project(place_rows_rated("critical", "low"));
    let node = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == crate::review_tree::NodeLevel::Rule)
        .expect("a rule node")
        .id
        .clone();
    let uri = format!("/api/projects/{pid}/review/sites?node={node}");
    let (status, page) = call_unfilled(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let rows = page["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 1, "{page}");
    let mut flags = std::collections::BTreeMap::new();
    for member in rows[0]["place_members"].as_array().expect("place_members") {
        flags.insert(
            member["key"].as_str().unwrap().to_string(),
            member["held"].as_bool().unwrap(),
        );
    }
    assert_eq!(flags.len(), 2, "{flags:?}");
    assert_eq!(flags.values().filter(|held| **held).count(), 1, "{flags:?}");
}

/// A node decision with no list at all is refused 422: the server cannot tell what the reviewer
/// saw, so it writes nothing.
#[tokio::test]
async fn a_node_decision_with_no_member_list_is_refused() {
    let (state, app, pid, _entry, place) = place_project(three_rule_place());
    let mut body = node_req(&place, DecisionState::Confirmed, "reviewed the place");
    body.seen_members = None;
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
    assert_eq!(value["code"], "members_not_sent", "{value}");
    assert!(
        state.decisions.active(&pid).is_empty(),
        "nothing is written"
    );

    // A site decision needs no list.
    let key = reviewed_members(&state, &pid, &place)[0].clone();
    let (status, value) = post_decision_raw(
        &app,
        &pid,
        req(&key, DecisionState::Confirmed, "reviewed by hand"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
}

// ── a place that exists only in the reviewed tree ───────────────────────────────────────────

/// One scan row at a line has no place in the sealed tree. A finding added at the same line makes
/// a place in the reviewed tree. The place decision is accepted, the export carries its record
/// over both rows, and the release gate passes the package. Before #1215 the place was an
/// `unknown_node`.
#[tokio::test]
async fn a_place_made_only_by_an_added_finding_is_decided_exported_and_released() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(vec![row("SEC-1", "src/place.rs", 9, "db.query(input)")]),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    assert!(
        entry.report.tree.as_ref().unwrap().places.is_empty(),
        "one row is no place in the sealed tree"
    );
    let scan_key = key_of_rule(&entry, "SEC-1");
    let added_key = add_finding(&state, &pid, &entry, "SEC-9", "low", 9);
    let place = reviewed_place_of(&state, &pid, &entry, &added_key);
    assert!(place.members.contains(&scan_key) && place.members.contains(&added_key));

    let body = node_req(&place.node_id(), DecisionState::Confirmed, "both are real");
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to.clone();
    covered.sort();
    let mut both = vec![scan_key.clone(), added_key.clone()];
    both.sort();
    assert_eq!(covered, both);

    let entries = released(&state, &pid, &entry)
        .unwrap_or_else(|problems| panic!("the gate refused the package: {problems:#?}"));
    let file = decisions_file(&entries);
    let records = file["decisions"].as_array().expect("decisions");
    let place_record = records
        .iter()
        .find(|d| d["scope"] == "node" && d["node_id"] == place.node_id().as_str())
        .unwrap_or_else(|| panic!("the place record is exported: {file}"));
    assert_eq!(place_record["applies_to"].as_array().unwrap().len(), 2);
    assert_eq!(records.len(), 3, "the place record and one per row: {file}");
    let site = |key: &str| ("site".to_string(), crate::report_export::site_id(key));
    let expected: std::collections::BTreeSet<(String, String)> = [
        ("node".to_string(), place.node_id().to_string()),
        site(&scan_key),
        site(&added_key),
    ]
    .into_iter()
    .collect();
    assert_eq!(record_set(&file), expected, "{file}");
}

// ── a closing ruling over an added finding ──────────────────────────────────────────────────

/// A place of two scan rows (Medium SEC-2, Low SEC-3) and a reviewer-added High SEC-9.
async fn place_with_an_added_high_row() -> (
    AppState,
    axum::Router,
    String,
    InspectionEntry,
    crate::review_tree::PlaceNode,
    String,
) {
    let rows: Vec<Finding> = three_rule_place()
        .into_iter()
        .filter(|f| f.rule_id != "SEC-1")
        .collect();
    let (state, app, pid, entry, _sealed_place) = place_project(rows);
    let added_key = add_finding(&state, &pid, &entry, "SEC-9", "high", 9);
    let place = reviewed_place_of(&state, &pid, &entry, &added_key);
    (state, app, pid, entry, place, added_key)
}

/// A place of two Low scan rows (SEC-2 and SEC-3) and a reviewer-added Medium SEC-9, so the
/// added row heads the place and a place ruling may close it (#1133 leaves a High row out).
async fn place_with_an_added_medium_row() -> (
    AppState,
    axum::Router,
    String,
    InspectionEntry,
    crate::review_tree::PlaceNode,
    String,
) {
    let rows: Vec<Finding> = three_rule_place()
        .into_iter()
        .filter(|f| f.rule_id != "SEC-1")
        .map(|mut f| {
            f.severity = "low".to_string();
            f
        })
        .collect();
    let (state, app, pid, entry, _sealed_place) = place_project(rows);
    let added_key = add_finding(&state, &pid, &entry, "SEC-9", "medium", 9);
    let place = reviewed_place_of(&state, &pid, &entry, &added_key);
    (state, app, pid, entry, place, added_key)
}

/// "This rule" is ruled a false positive where the added row heads the place: the route
/// checks it against that head, the package records the added row as the carrier, and the gate
/// passes it.
#[tokio::test]
async fn a_closing_ruling_at_an_added_head_has_the_same_head_in_the_route_the_package_and_the_gate()
{
    let (state, app, pid, entry, place, added_key) = place_with_an_added_medium_row().await;
    assert_eq!(
        place.carrier, added_key,
        "the reviewed place is headed by the added Medium row"
    );
    // The two scan rows are ruled on by name first, so only the added row is left to rule on.
    let (sec2, sec3) = (key_of_rule(&entry, "SEC-2"), key_of_rule(&entry, "SEC-3"));
    for key in [&sec2, &sec3] {
        let (status, value) = post_decision(
            &state,
            &app,
            &pid,
            req(key, DecisionState::Confirmed, "reviewed by hand"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
    }
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(
            &place.node_id(),
            RulingScope::ThisRule,
            vec![sec2.clone(), sec3.clone()],
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![added_key.clone()]);

    let entries = released(&state, &pid, &entry)
        .unwrap_or_else(|problems| panic!("the gate refused the package: {problems:#?}"));
    let file = decisions_file(&entries);
    let records = file["decisions"].as_array().expect("decisions");
    let place_record = records
        .iter()
        .find(|d| d["scope"] == "node" && d["node_id"] == place.node_id().as_str())
        .unwrap_or_else(|| panic!("the place record is exported: {file}"));
    assert_eq!(place_record["ruling_scope"], "this_rule");
    assert_eq!(
        place_record["carrier"],
        crate::report_export::site_id(&added_key),
        "the package names the added row as the head the ruling was made at"
    );
    let site = |key: &str| ("site".to_string(), crate::report_export::site_id(key));
    let expected: std::collections::BTreeSet<(String, String)> = [
        ("node".to_string(), place.node_id().to_string()),
        site(&sec2),
        site(&sec3),
        site(&added_key),
    ]
    .into_iter()
    .collect();
    assert_eq!(record_set(&file), expected, "{file}");
}

/// A ruling on the whole place over a place that holds an added High row is refused, whether the
/// row is written or only heads the place.
#[tokio::test]
async fn a_whole_place_ruling_over_an_added_high_row_is_refused() {
    let (state, app, pid, _entry, place, _added_key) = place_with_an_added_high_row().await;
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        closing_place_req(&place.node_id(), RulingScope::WholePlace, Vec::new()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "whole_place_high_severity", "{value}");
    assert!(
        value["message"]
            .as_str()
            .unwrap_or_default()
            .contains("SEC-9"),
        "{value}"
    );
    assert!(
        state.decisions.active(&pid).is_empty(),
        "nothing is written"
    );
}

// ── nodes made by a split ───────────────────────────────────────────────────────────────

/// Three SEC-1 rows in three files, one rule group. The app, the project, the entry and the key of
/// each row.
fn three_row_project() -> (AppState, axum::Router, String, InspectionEntry, Vec<String>) {
    let (state, app, pid) = app_with_project();
    let rows = vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-1", "src/c.rs", 30, "let c = secret_c();"),
    ];
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(&pid, report_of(rows), InspectionKind::Full),
        ))
        .unwrap();
    let keys = ["src/a.rs", "src/b.rs", "src/c.rs"]
        .iter()
        .map(|p| {
            entry
                .report
                .findings
                .iter()
                .find(|f| f.path == *p)
                .unwrap()
                .site_key
                .clone()
        })
        .collect();
    (state, app, pid, entry, keys)
}

/// Move `keys` to a sub-group called `name`; the split edit ids.
async fn split(app: &axum::Router, pid: &str, keys: &[String], name: &str) -> Vec<String> {
    let (status, value) = call(
        app,
        "POST",
        &format!("/api/projects/{pid}/edits/split"),
        Some(serde_json::json!({
            "keys": keys, "subgroup": name, "reason": "they differ", "by": "zach"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["edits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect()
}

/// The sub-group of the reviewed tree that holds `key`.
fn reviewed_sub_of(state: &AppState, pid: &str, entry: &InspectionEntry, key: &str) -> String {
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, entry);
    reviewed
        .report()
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| {
            n.level == crate::review_tree::NodeLevel::Subgroup && n.members.iter().any(|m| m == key)
        })
        .expect("a sub-group holds the row")
        .id
        .clone()
}

/// A sub-group that exists only because of a split is decided, and Undo clears the node record
/// and the row it wrote.
#[tokio::test]
async fn a_node_made_by_a_split_is_decided_and_the_undo_clears_it() {
    let (state, app, pid, entry, keys) = three_row_project();
    let moved = vec![keys[0].clone()];
    split(&app, &pid, &moved, "special").await;
    let node = reviewed_sub_of(&state, &pid, &entry, &keys[0]);
    assert!(
        !entry
            .report
            .tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == node),
        "the sealed tree has no such node: {node}"
    );

    let body = node_req(&node, DecisionState::Confirmed, "the special one is real");
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, moved);
    assert_eq!(
        state.decisions.active(&pid).len(),
        2,
        "the node and its row"
    );

    let (status, value) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions/{}/revoke", done.decision.id),
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert!(state.decisions.active(&pid).is_empty(), "undone: {value}");
}

/// A split that moves every row out of a sealed sub-group removes the sub-group from the tree the
/// screens show. Its sealed id is no longer a node: a decision on it is refused, nothing written.
#[tokio::test]
async fn a_sealed_node_that_a_split_removed_is_refused() {
    let (state, app, pid, entry, keys) = three_row_project();
    let sealed_sub = reviewed_sub_of(&state, &pid, &entry, &keys[0]);
    assert!(
        entry
            .report
            .tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == sealed_sub),
        "the sealed tree has the sub-group"
    );
    split(&app, &pid, &keys, "everything").await;
    assert_ne!(
        reviewed_sub_of(&state, &pid, &entry, &keys[0]),
        sealed_sub,
        "the rows moved"
    );

    let mut body = node_req(&sealed_sub, DecisionState::Confirmed, "the old group");
    body.seen_members = Some(
        keys.iter()
            .map(|key| SeenMember::undecided(key, false))
            .collect(),
    );
    let (status, value) = post_decision_raw(&app, &pid, body).await;
    assert!(!status.is_success(), "{status}: {value}");
    assert_eq!(value["code"], "unknown_node", "{value}");
    assert!(
        state.decisions.active(&pid).is_empty(),
        "nothing is written"
    );
}

/// A split is discarded while the sub-group it made carries a live node decision: the discard is
/// refused with a plain reason, the edit stays active and the decision stays live.
#[tokio::test]
async fn discarding_a_split_with_a_live_node_decision_is_refused_with_the_reason() {
    let (state, app, pid, entry, keys) = three_row_project();
    let edits = split(&app, &pid, &[keys[0].clone()], "special").await;
    let node = reviewed_sub_of(&state, &pid, &entry, &keys[0]);
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        node_req(&node, DecisionState::Confirmed, "the special one is real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");

    let (status, value) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/edits/{}/discard", edits[0]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(
        value["message"], "Undo the decision on this group first.",
        "{value}"
    );
    assert_eq!(
        reviewed_sub_of(&state, &pid, &entry, &keys[0]),
        node,
        "the split still applies"
    );
    assert!(
        state
            .edits
            .list(&pid)
            .into_iter()
            .find(|e| e.id == edits[0])
            .is_some_and(|e| e.discarded_at.is_none()),
        "the edit is not discarded"
    );
    assert_eq!(state.decisions.active(&pid).len(), 2, "still live");
}

/// The node decision is undone by its record id first: the split discard then goes through and
/// the sub-group leaves the tree.
#[tokio::test]
async fn discarding_a_split_after_its_node_decision_is_undone_goes_through() {
    let (state, app, pid, entry, keys) = three_row_project();
    let edits = split(&app, &pid, &[keys[0].clone()], "special").await;
    let node = reviewed_sub_of(&state, &pid, &entry, &keys[0]);
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        node_req(&node, DecisionState::Confirmed, "the special one is real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();

    let (status, value) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions/{}/revoke", done.decision.id),
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert!(state.decisions.active(&pid).is_empty(), "undone: {value}");

    let (status, value) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/edits/{}/discard", edits[0]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert!(value["edit"]["discarded_at"].is_string(), "{value}");
    assert_ne!(
        reviewed_sub_of(&state, &pid, &entry, &keys[0]),
        node,
        "the sub-group is gone"
    );
    assert!(state.decisions.active(&pid).is_empty(), "{value}");
}

// ── a ruling from a promoted head, and from a head that is not promoted ───────────────────────

/// A place of three rules where SEC-1 is closed by name, so SEC-2 heads the place (the prompt
/// does not draw SEC-1). `state` is then ruled from that promoted head; SEC-1 must keep its
/// ruling.
async fn promoted_head_leaves_a_closed_row_alone(state: DecisionState) {
    let (state_, app, pid, entry, place) = place_project(three_rule_place());
    let (a, b, c) = (
        key_of_rule(&entry, "SEC-1"),
        key_of_rule(&entry, "SEC-2"),
        key_of_rule(&entry, "SEC-3"),
    );
    // SEC-1 is High, so it is ruled out by name; a place ruling leaves it out (#1133).
    let (status, value) = post_decision(
        &state_,
        &app,
        &pid,
        req(&a, DecisionState::FalsePositive, "the input is a constant"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (status, value) = post_decision(
        &state_,
        &app,
        &pid,
        node_req(&place, state.clone(), "ticket PORTAL-1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to.clone();
    covered.sort();
    let mut open_two = vec![b.clone(), c.clone()];
    open_two.sort();
    assert_eq!(
        covered, open_two,
        "only the rows the prompt drew are written"
    );
    let active = state_.decisions.active(&pid);
    for key in [&b, &c] {
        let latest = active.iter().rfind(|d| &d.key == key).unwrap();
        assert_eq!(latest.state, state, "{key}: {active:#?}");
    }
    let latest_on_a = active.iter().rfind(|d| d.key == a).unwrap();
    assert_eq!(
        latest_on_a.state,
        DecisionState::FalsePositive,
        "the row closed earlier keeps its ruling: {active:#?}"
    );
}

/// The place list under a promoted head holds the rows closed by an earlier ruling, though
/// the prompt does not draw them. A Confirmed ruling from that head leaves them alone.
#[tokio::test]
async fn a_confirmed_ruling_from_the_promoted_head_leaves_a_row_closed_by_the_place_alone() {
    promoted_head_leaves_a_closed_row_alone(DecisionState::Confirmed).await;
}

/// The same for Tech debt.
#[tokio::test]
async fn a_tech_debt_ruling_from_the_promoted_head_leaves_a_closed_row_alone() {
    promoted_head_leaves_a_closed_row_alone(DecisionState::TechDebtLater).await;
}

/// Every row closed by a whole-place ruling: the stored carrier still heads the place, the prompt
/// draws every row and plans to write them, so Confirmed on the place writes both. It is not
/// refused as a place with no sites.
#[tokio::test]
async fn confirmed_on_a_place_whose_rows_are_all_closed_writes_them_all() {
    use camerata_api_types::decisions::RulingScope;
    let (state, app, pid, entry, place) = place_project(place_rows_rated("low", "low"));
    let (a, b) = (key_of_rule(&entry, "SEC-1"), key_of_rule(&entry, "SEC-2"));
    let mut whole = node_req(
        &place,
        DecisionState::FalsePositive,
        "nothing is wrong here",
    );
    whole.ruling_scope = Some(RulingScope::WholePlace);
    let (status, value) = post_decision(&state, &app, &pid, whole).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        node_req(
            &place,
            DecisionState::Confirmed,
            "on second thought both are real",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to.clone();
    covered.sort();
    let mut both = vec![a.clone(), b.clone()];
    both.sort();
    assert_eq!(covered, both);
    let active = state.decisions.active(&pid);
    for key in [&a, &b] {
        let latest = active.iter().rfind(|d| &d.key == key).unwrap();
        assert_eq!(latest.state, DecisionState::Confirmed, "{key}: {active:#?}");
    }
}

/// The carrier is open and a carried row was closed through another node (a rule group). The
/// prompt draws that row and plans to write it, so Confirmed on the place writes it.
#[tokio::test]
async fn confirmed_on_a_place_writes_a_carried_row_closed_through_a_rule_group() {
    let (state, app, pid, entry, place) = place_project(place_rows_rated("low", "low"));
    let (a, b) = (key_of_rule(&entry, "SEC-1"), key_of_rule(&entry, "SEC-2"));
    let tree = entry.report.tree.as_ref().unwrap();
    let rule_node = tree
        .nodes
        .iter()
        .find(|n| {
            n.level == crate::review_tree::NodeLevel::Rule
                && tree.batch_members(&n.id) == vec![b.clone()]
        })
        .expect("a rule group holding only SEC-2")
        .id
        .clone();
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        node_req(&rule_node, DecisionState::FalsePositive, "not real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    // The precondition: the rule group closed SEC-2 and the carrier is still open.
    let before = state.decisions.active(&pid);
    let closed_b = before
        .iter()
        .rfind(|d| d.key == b)
        .expect("a record on SEC-2");
    assert_eq!(closed_b.state, DecisionState::FalsePositive, "{before:#?}");
    assert!(before.iter().all(|d| d.key != a), "the carrier is open");
    let (status, value) = post_decision(
        &state,
        &app,
        &pid,
        node_req(&place, DecisionState::Confirmed, "both are real"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to.clone();
    covered.sort();
    let mut both = vec![a.clone(), b.clone()];
    both.sort();
    assert_eq!(covered, both, "{done:#?}");
    let active = state.decisions.active(&pid);
    for key in [&a, &b] {
        let latest = active.iter().rfind(|d| &d.key == key).unwrap();
        assert_eq!(latest.state, DecisionState::Confirmed, "{key}: {active:#?}");
    }
}
