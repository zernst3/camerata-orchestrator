#![allow(clippy::unwrap_used)]
//! The client package says what the reviewer saw and decided in the review table. Every test
//! drives the server's own routes over a made-up project on disk and reads the package back.

#[path = "common/triaged.rs"]
mod triaged;

use camerata_api_types::decisions::WhyStopped;
use camerata_api_types::review_view::AppliedBound;
use camerata_server::onboard::{CoverageNote, ScanReport};
use camerata_server::scan_ledger::{
    AuditedDependencyFile, RuleTier, ScanInputFacts, SkipReason, SkippedFile,
};
use serde_json::{json, Value};
use triaged::{json_row, row, triaged, Triaged, CRITICAL_RULE, FLOOR_RULE, PLAIN_RULE};

/// Make the saved rows of `paths` what an older build saved: medium, with no note of a rule limit.
fn as_an_older_build_saved(report: &mut Value, paths: &[&str]) {
    for f in report["findings"].as_array_mut().unwrap() {
        if paths.contains(&f["path"].as_str().unwrap()) {
            f["severity"] = json!("medium");
            if let Some(captures) = f["captures"].as_object_mut() {
                captures.remove("severity_adjustments");
                captures.remove("severity_raised_when_loaded");
            }
        }
    }
}

/// The sub-group node of the row at `path`.
async fn group_of(t: &Triaged, path: &str) -> String {
    let report = t.get("/reviewed-report").await;
    let row = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == path)
        .unwrap();
    row["group_path"][2].as_str().unwrap().to_string()
}

// ── 1. severity ───────────────────────────────────────────────────────────────────────────

/// An inspection an older build saved: its rows of a rule with a minimum of high are medium. The
/// table shows them high from the first read, says why, and the package says the same.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_of_an_older_inspection_is_raised_in_the_table_before_any_decision() {
    let t = triaged(vec![
        row(FLOOR_RULE, "src/old.rs", 4, "medium"),
        row(PLAIN_RULE, "src/plain.rs", 7, "medium"),
    ])
    .reopened(|r| as_an_older_build_saved(r, &["src/old.rs"]));

    let shown = t.row_at("src/old.rs").await;
    assert_eq!(shown.severity, "high", "the table shows the rule's minimum");
    let bounds = shown.severity_bounds.as_ref().unwrap();
    assert_eq!(bounds.applied[0].bound, AppliedBound::Floor);
    assert_eq!(bounds.applied[0].from, "medium");
    assert_eq!(t.row_at("src/plain.rs").await.severity, "medium");
    let gate = t.gate().await;
    assert_eq!(gate.held.len(), 1, "the raised row waits for a decision");
    assert_eq!(gate.held[0].key, shown.site_key);

    t.decide(json!("site"), &shown.site_key, "confirmed", "read it")
        .await;
    let files = t.package().await.unwrap();
    assert_eq!(json_row(&files, "src/old.rs")["severity"], "high");
    assert_eq!(json_row(&files, "src/plain.rs")["severity"], "medium");
}

/// A group decision made while the rows showed medium did not show them as high: each raised row
/// is asked about again, and a decision made since counts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_from_before_the_raise_does_not_count_and_one_after_it_does() {
    let t = triaged(vec![
        row(FLOOR_RULE, "src/a.rs", 4, "high"),
        row(FLOOR_RULE, "src/b.rs", 5, "high"),
    ]);
    let group = group_of(&t, "src/a.rs").await;
    t.decide(json!({ "node": group }), "", "tech_debt_later", "later")
        .await;
    assert!(t.gate().await.held.is_empty(), "decided with their group");

    // The app is opened again in a later second than the decision's, the unit times are kept in.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let t = t.reopened(|r| as_an_older_build_saved(r, &["src/a.rs", "src/b.rs"]));
    assert_eq!(t.gate().await.held.len(), 2, "neither was shown as high");
    let refused = t.package().await.unwrap_err();
    assert!(
        refused.contains("Its severity was raised after it was decided with its group"),
        "{refused}"
    );

    let group = group_of(&t, "src/a.rs").await;
    t.decide(
        json!({ "node": group }),
        "",
        "tech_debt_later",
        "seen as high",
    )
    .await;
    assert!(t.gate().await.held.is_empty(), "seen as high and decided");
    assert_eq!(
        json_row(&t.package().await.unwrap(), "src/a.rs")["severity"],
        "high"
    );
    // Another start does not ask again.
    let t = t.reopened(|_| {});
    assert!(t.gate().await.held.is_empty(), "asked once, not each start");
}

/// The reviewer's own severity stands, below the rule's minimum, in the table and the package.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_severity_the_reviewer_set_stays_through_a_reload_and_into_the_package() {
    let t = triaged(vec![row(FLOOR_RULE, "src/mine.rs", 4, "medium")]);
    let key = t.row_at("src/mine.rs").await.site_key;
    t.post(
        "/edits",
        json!({ "key": key, "field": "severity", "new": "low", "reason": "unreachable", "by": "reviewer" }),
    )
    .await;
    let t = t.reopened(|r| as_an_older_build_saved(r, &["src/mine.rs"]));
    let shown = t.row_at("src/mine.rs").await;
    assert_eq!(shown.severity, "low");
    assert!(t.gate().await.held.is_empty(), "their edit is the decision");
    assert_eq!(
        json_row(&t.package().await.unwrap(), "src/mine.rs")["severity"],
        "low"
    );
}

/// A row the reviewer gave to another rule takes that rule's minimum at once, in the table and in
/// the package, and waits for a decision as the high row it now is.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_moved_to_another_rule_takes_its_minimum_in_the_table_and_the_package() {
    let t = triaged(vec![row(PLAIN_RULE, "src/moved.rs", 4, "medium")]);
    let key = t.row_at("src/moved.rs").await.site_key;
    t.post(
        "/edits",
        json!({ "key": key, "field": "rule_id", "new": FLOOR_RULE, "reason": "fits better", "by": "reviewer" }),
    )
    .await;
    let shown = t.row_at("src/moved.rs").await;
    assert_eq!(shown.rule_id, FLOOR_RULE);
    assert_eq!(shown.severity, "high");
    for held in t.gate().await.held {
        t.decide(json!("site"), &held.key, "confirmed", "read it")
            .await;
    }
    let files = t.package().await.unwrap();
    assert_eq!(json_row(&files, "src/moved.rs")["severity"], "high");
}

/// A second passes between two steps: the unit the times of decisions and edits are kept in.
async fn a_later_second() {
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
}

/// Decide the group of the row at `path` as planned debt.
async fn decide_group_of(t: &Triaged, path: &str) {
    let group = group_of(t, path).await;
    t.decide(json!({ "node": group }), "", "tech_debt_later", "later")
        .await;
}

/// Change one field of the row at `path`, and return the id of the edit.
async fn edit_row(t: &Triaged, path: &str, field: &str, new: &str) -> String {
    let key = t.row_at(path).await.site_key;
    let made = t
        .post(
            "/edits",
            json!({ "key": key, "field": field, "new": new, "reason": "fits better", "by": "reviewer" }),
        )
        .await;
    made["edit"]["id"].as_str().unwrap().to_string()
}

/// How many rows are open: in the whole table, and in the group of the row at `path`.
async fn open_rows(t: &Triaged, path: &str) -> [u64; 2] {
    let group = group_of(t, path).await;
    let tree = t.get("/review/tree").await;
    let nodes = tree["nodes"].as_array().unwrap();
    let node = nodes.iter().find(|n| n["id"] == group.as_str()).unwrap();
    let shell = t.get("/review").await;
    [&shell["counts"]["unresolved"], &node["counts"]["open"]].map(|n| n.as_u64().unwrap())
}

/// The row at `path` is high and waits for a decision, the export says why, and a decision made
/// now counts.
async fn is_asked_about_again(t: &Triaged, path: &str, severity: &str) {
    let shown = t.row_at(path).await;
    assert_eq!(shown.severity, severity);
    let gate = t.gate().await;
    let held: Vec<_> = gate.held.iter().map(|h| h.key.as_str()).collect();
    assert_eq!(
        held,
        [&shown.site_key],
        "its group did not see it {severity}"
    );
    // The table, the counts and the gate say the same: open again, and why.
    let why = WhyStopped::SeverityWentUp;
    assert!(shown.decision.is_none(), "{shown:?}");
    let stopped = shown.stopped_decision.as_ref().expect("what it was");
    assert_eq!(stopped.why, why);
    assert_eq!(gate.held[0].stopped, Some(why));
    assert_eq!(
        gate.held[0].detail,
        format!("{severity}, decide it again: {}", why.phrase())
    );
    assert_eq!(open_rows(t, path).await, [1, 1], "the strip and the group");
    let refused = t.package().await.unwrap_err();
    assert!(
        refused.contains("Its severity was raised after it was decided with its group"),
        "{refused}"
    );
    a_later_second().await;
    decide_group_of(t, path).await;
    assert!(
        t.gate().await.held.is_empty(),
        "seen as {severity} and decided"
    );
    assert_eq!(open_rows(t, path).await, [0, 0]);
    let again = t.row_at(path).await;
    assert!(again.stopped_decision.is_none());
    let replaces = again.decision.unwrap().replaces.expect("named, not silent");
    assert_eq!(replaces.id, stopped.decision.id);
    let records = t.get("/decisions").await["decisions"].clone();
    let earlier = records.as_array().unwrap().iter();
    let mut earlier = earlier.filter(|d| d["id"] == replaces.id.as_str());
    assert!(earlier.next().unwrap()["revoked_at"].is_null(), "it stays");
    assert_eq!(
        json_row(&t.package().await.unwrap(), path)["severity"],
        severity
    );
}

/// A group decided at medium, then one of its rows moved to a rule with a minimum of high: the
/// decision was not made on a high row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_does_not_cover_a_row_a_later_rule_edit_made_high() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 5, "medium"),
    ]);
    decide_group_of(&t, "src/a.rs").await;
    assert!(t.gate().await.held.is_empty());
    a_later_second().await;
    edit_row(&t, "src/a.rs", "rule_id", FLOOR_RULE).await;
    is_asked_about_again(&t, "src/a.rs", "high").await;
}

/// #1713: **Apply to them too** was pressed while the row was medium, had to wait for the server,
/// and arrives after the row was made high. It was not decided as high, so it is asked about again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_apply_that_waited_does_not_cover_a_row_made_high_meanwhile() {
    for waited in [true, false] {
        let t = triaged(vec![
            row(PLAIN_RULE, "src/a.rs", 4, "medium"),
            row(PLAIN_RULE, "src/b.rs", 5, "medium"),
        ]);
        let key = t.row_at("src/a.rs").await.site_key;
        t.decide(json!("site"), &key, "ignored", "accepted").await;
        let group = group_of(&t, "src/b.rs").await;
        let decided = t
            .decide(json!({ "node": group }), "", "tech_debt_later", "later")
            .await;
        assert_eq!(decided["kept"][0]["key"], key.as_str(), "{decided}");
        let pressed = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        a_later_second().await;
        edit_row(&t, "src/a.rs", "rule_id", FLOOR_RULE).await;
        a_later_second().await;
        let id = decided["decision"]["id"].as_str().unwrap();
        let mut body = json!({ "seen": decided["kept"] });
        if waited {
            body["decided_at"] = json!(pressed);
        }
        let path = format!("/decisions/{id}/apply-to-kept");
        assert_eq!(t.post(&path, body).await["replaced"], 1);
        if waited {
            is_asked_about_again(&t, "src/a.rs", "high").await;
        } else {
            assert!(t.gate().await.held.is_empty(), "pressed on a high row");
        }
    }
}

/// **Apply to them too** pressed on a screen that still shows the row medium, after another window
/// made it high: nothing is written and the answer says which row and why, whether it waited or not.
/// Pressed again on the row as it is, it counts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_apply_from_a_screen_that_shows_the_row_less_severe_is_refused() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 5, "medium"),
    ]);
    let key = t.row_at("src/a.rs").await.site_key;
    t.decide(json!("site"), &key, "ignored", "accepted").await;
    let group = group_of(&t, "src/b.rs").await;
    let decided = t
        .decide(json!({ "node": group }), "", "tech_debt_later", "later")
        .await;
    let pressed = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    a_later_second().await;
    edit_row(&t, "src/a.rs", "rule_id", FLOOR_RULE).await;
    a_later_second().await;
    let id = decided["decision"]["id"].as_str().unwrap();
    let path = format!("/decisions/{id}/apply-to-kept");
    let mut seen = decided["kept"].clone();
    seen[0]["severity"] = json!("medium");
    for body in [
        json!({ "seen": seen }),
        json!({ "seen": seen, "decided_at": pressed }),
    ] {
        let (status, said) = t.bytes("POST", &path, Some(body)).await;
        let said: Value = serde_json::from_slice(&said).unwrap();
        assert_eq!(status, axum::http::StatusCode::CONFLICT, "{said}");
        assert_eq!(said["code"], "members_changed", "{said}");
        let message = said["message"].as_str().unwrap();
        assert!(
            message.contains("src/a.rs:4 is high now and was medium"),
            "{message}"
        );
        assert!(camerata_api_types::decisions::is_members_changed(message));
    }
    let stands = t.row_at("src/a.rs").await.decision.unwrap();
    assert_eq!(stands.reason, "accepted", "nothing was written");

    seen[0]["severity"] = json!("high");
    let done = t.post(&path, json!({ "seen": seen })).await;
    assert_eq!(done["replaced"], 1, "{done}");
    assert!(t.gate().await.held.is_empty(), "pressed on a high row");
}

/// The same for a departure the reviewer calls a defect: the ceiling of departures falls away.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_does_not_cover_a_departure_a_later_edit_made_a_defect() {
    let departure = |path: &str, line| {
        let mut f = row(FLOOR_RULE, path, line, "medium");
        f.kind = Some(camerata_api_types::audit::FindingKind::Deviation(
            camerata_api_types::audit::DeviationKind {
                deviating_sites: 2,
                assessed_sites: Some(9),
                convention_option_id: None,
                convention_label: "Checked by the caller".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: Some(7),
            },
        ));
        f
    };
    let t = triaged(vec![departure("src/a.rs", 4), departure("src/b.rs", 5)]);
    assert_eq!(t.row_at("src/a.rs").await.severity, "medium");
    decide_group_of(&t, "src/a.rs").await;
    a_later_second().await;
    edit_row(&t, "src/a.rs", "kind", "defect").await;
    is_asked_about_again(&t, "src/a.rs", "high").await;
}

/// A row its group decided as high, then lowered by the reviewer and put back: they have seen it
/// high, and are not asked again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_lower_severity_taken_back_does_not_ask_about_a_row_decided_as_high() {
    let t = triaged(vec![
        row(FLOOR_RULE, "src/a.rs", 4, "high"),
        row(FLOOR_RULE, "src/b.rs", 5, "high"),
    ]);
    decide_group_of(&t, "src/a.rs").await;
    a_later_second().await;
    let edit = edit_row(&t, "src/a.rs", "severity", "low").await;
    a_later_second().await;
    t.post(&format!("/edits/{edit}/discard"), json!({})).await;
    assert_eq!(t.row_at("src/a.rs").await.severity, "high");
    assert!(t.gate().await.held.is_empty());
}

/// The rule edit taken back and made again: the row is high since the last of the two.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_edit_taken_back_and_made_again_counts_from_the_last_time() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 5, "medium"),
    ]);
    let first = edit_row(&t, "src/a.rs", "rule_id", FLOOR_RULE).await;
    a_later_second().await;
    t.post(&format!("/edits/{first}/discard"), json!({})).await;
    decide_group_of(&t, "src/a.rs").await;
    a_later_second().await;
    edit_row(&t, "src/a.rs", "rule_id", FLOOR_RULE).await;
    is_asked_about_again(&t, "src/a.rs", "high").await;
}

/// Two high rows decided as a group, then one of them moved to a rule with a minimum of critical:
/// the decision was not made on a critical row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_does_not_cover_a_high_row_a_later_rule_edit_made_critical() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 5, "high"),
    ]);
    decide_group_of(&t, "src/a.rs").await;
    assert!(t.gate().await.held.is_empty());
    a_later_second().await;
    edit_row(&t, "src/a.rs", "rule_id", CRITICAL_RULE).await;
    is_asked_about_again(&t, "src/a.rs", "critical").await;
}

/// The same edit taken back: the row is high again, as it was when its group was decided.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_step_to_critical_taken_back_does_not_ask_about_a_row_decided_as_high() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 5, "high"),
    ]);
    decide_group_of(&t, "src/a.rs").await;
    a_later_second().await;
    let edit = edit_row(&t, "src/a.rs", "rule_id", CRITICAL_RULE).await;
    a_later_second().await;
    t.post(&format!("/edits/{edit}/discard"), json!({})).await;
    assert_eq!(t.row_at("src/a.rs").await.severity, "high");
    assert!(t.gate().await.held.is_empty());
}

// ── names of the client's own files ───────────────────────────────────────────────────────

/// A group decided at medium, then a new inspection of the project that finds one of its rows high
/// by itself: the decision lives on in the project, and it was not made on a high row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_does_not_cover_a_row_the_next_inspection_finds_high() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 5, "medium"),
    ]);
    decide_group_of(&t, "src/a.rs").await;
    assert!(t.package().await.is_ok(), "decided at medium");
    a_later_second().await;
    let store = t.state.inspections();
    let mut next = store.latest(&t.project_id).unwrap();
    for f in &mut next.report.findings {
        if f.path == "src/a.rs" {
            f.severity = "high".to_string();
        }
    }
    store.append(next).unwrap();
    is_asked_about_again(&t, "src/a.rs", "high").await;
}

/// A client may call a file or a folder what our check looks for in a text. The package is made,
/// every file names the place in full, and a text that quotes it keeps it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_package_names_a_clients_file_that_reads_like_a_word_of_our_own() {
    let names = [
        "src/hw (problem 3) solution.rs",
        "src/hw (problem 3)-old.rs",
        "src/hw (problem 3)",
        "src/hw (problem 3).rs",
        "non_github/a.rs",
        "(problem 7)/a.rs",
    ];
    for name in names {
        let mut quoted = row(PLAIN_RULE, "src/other.rs", 9, "medium");
        quoted.detail = format!(
            "A value of {name} is not checked \u{2014} The caller in {name} passes it on \
             (problem 4)."
        );
        // The AI's own texts name other problems by their number, which becomes their place.
        for (key, value) in [("finder-piece", "p1"), ("finder-problem", "3")] {
            quoted.captures.insert(key.to_string(), value.to_string());
        }
        let t = triaged(vec![row(PLAIN_RULE, name, 4, "high"), quoted]);
        let key = t.row_at(name).await.site_key;
        t.decide(json!("site"), &key, "confirmed", "read it").await;
        let files = t.package().await.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(json_row(&files, name)["path"], name);
        let detail = json_row(&files, "src/other.rs")["detail"].to_string();
        assert!(
            detail.contains(&format!("The caller in {name} passes it on")),
            "{detail}"
        );
        assert!(!detail.contains("(problem 4)"), "{detail}");
        let squeezed = |s: &str| s.split_whitespace().collect::<String>();
        assert!(
            squeezed(&triaged::pdf_text(&files)).contains(&squeezed(name)),
            "{name}"
        );
    }
}

/// A problem that two sources found is one row, and the row names the second source. The key of
/// that source holds our own name for a repository outside GitHub, so the files name it by its id.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_package_of_a_repository_outside_github_names_the_second_source_of_a_row_by_its_id() {
    const OTHER: &str = "non_github/shop";
    let key = format!("{OTHER}\u{0}README.md\u{0}0123456789abcdef\u{0}0");
    let mut found_twice = row(PLAIN_RULE, "README.md", 1, "medium");
    found_twice.repo = OTHER.to_string();
    found_twice.snippet = "A shop.".to_string();
    found_twice.flagged_by = vec![camerata_server::review_tree::FlaggedBy {
        rule_id: PLAIN_RULE.to_string(),
        tool: Some("semgrep".to_string()),
        site_key: key.clone(),
        path: "README.md".to_string(),
        line: 1,
    }];
    let plain = row(PLAIN_RULE, "src/a.rs", 4, "medium");
    let t = triaged::triaged_beside(&[OTHER], vec![plain], |r| r.findings.push(found_twice));
    let files = t.package().await.unwrap();
    let source = &json_row(&files, "README.md")["flagged_by"][0];
    assert_eq!(
        source["site_id"],
        camerata_server::report_export::site_id(&key)
    );
    for (name, bytes) in &files {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("non_github"), "{name}");
        assert!(!text.contains("\"site_key\""), "{name}");
    }
}

/// The files no row is about: the dependency files that were checked, the ones a note names and the
/// files that were not read. Their names stand in the PDF and don't stop the export.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_package_lists_a_clients_file_no_row_is_about_that_reads_like_a_word_of_our_own() {
    let squeezed = |s: &str| s.split_whitespace().collect::<String>();
    let made = |change: fn(&mut ScanReport)| async move {
        let mut one = row(PLAIN_RULE, "src/a.rs", 4, "medium");
        one.detail = "The value is not checked.".to_string();
        let t = triaged::triaged_with(vec![one], change);
        t.package().await
    };
    // The dependency files that were checked, each also stated in the data for tools.
    let files = made(|report| {
        report.ledger.record_audited_dependency_files(
            [
                "non_github/package-lock.json",
                "homework (problem 3) solution/package-lock.json",
            ]
            .map(|path| AuditedDependencyFile {
                repo: triaged::REPO.to_string(),
                path: path.to_string(),
                vendored: false,
            })
            .to_vec(),
        );
    })
    .await
    .unwrap_or_else(|e| panic!("checked: {e}"));
    let data: Value = serde_json::from_slice(&files["json/inspection.json"]).unwrap();
    let listed = data["dependency_files_checked"].as_array().unwrap();
    let pdf = squeezed(&triaged::pdf_text(&files));
    assert_eq!(listed.len(), 2);
    for file in listed {
        assert_eq!(file["repo"], triaged::REPO);
        assert!(pdf.contains(&squeezed(file["path"].as_str().unwrap())));
    }
    // The manifests no lockfile covers, the files that could not be copied for the dependency check
    // or the code tools, and an include that was not followed.
    for (tool, text) in [
        ("osv-scanner", "Dependency manifests not audited (no lockfile): homework (problem 3) solution/package.json, \
         non_github/package.json and 2 more. osv-scanner reads lockfiles, so the packages these \
         declare were not checked for known vulnerabilities."),
        ("osv-scanner", "1 file(s) could not be copied into the private copy of the repository the \
         tools run on, so those tools did not check them: homework (problem 3) \
         solution/package-lock.json."),
        ("private-copy", "2 file(s) could not be copied into the private copy of the repository the \
         tools run on, so those tools did not check them: homework (problem 3) solution/a.ts, \
         non_github/a.ts."),
        ("osv-scanner", "A requirements file names a file outside the repository or by a path that \
         is not plain, which is not read, so the packages listed there were not checked: homework \
         (problem 3) solution/yarn.lock, non_github/yarn.lock."),
    ] {
        let mut one = row(PLAIN_RULE, "src/a.rs", 4, "medium");
        one.detail = "The value is not checked.".to_string();
        let t = triaged::triaged_with(vec![one], |report| {
            report.coverage_notes.push(CoverageNote {
                tool: tool.to_string(),
                message: text.to_string(),
                repo: Some(triaged::REPO.to_string()),
                tool_failed: false,
            });
        });
        let files = t.package().await.unwrap_or_else(|e| panic!("{text}: {e}"));
        assert!(squeezed(&triaged::pdf_text(&files)).contains("homework(problem3)solution/"));
    }
    // The files that were not read, one of them called exactly like a number of ours.
    let files = made(|report| {
        report.ledger.record_input(ScanInputFacts {
            skipped_files: ["(problem 3)", "non_github/big.sql"]
                .map(|path| SkippedFile {
                    repo: triaged::REPO.to_string(),
                    path: path.to_string(),
                    reason: SkipReason::Oversize,
                    bytes: Some(2_000_000),
                })
                .to_vec(),
            ..ScanInputFacts::default()
        });
    })
    .await
    .unwrap_or_else(|e| panic!("not read: {e}"));
    let pdf = squeezed(&triaged::pdf_text(&files));
    assert!(pdf.contains("(problem3)(") && pdf.contains("non_github/big.sql"));
}

/// A project of two repositories, one on GitHub or not, and a check that did not finish in the
/// second one on two files with odd names. Its rule is clean nowhere, and every file that names
/// the gap names the repository and the files as the client knows them.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_check_that_did_not_finish_is_a_gap_of_its_repository_in_every_file() {
    const FILES: &str = "homework (problem 3) solution/a.ts, non_github/a.ts";
    let what = format!("Semgrep check taint-xss-js ran out of time and did not finish on {FILES}");
    for (other, named) in [("acme/shop", "acme/shop"), ("non_github/shop", "shop")] {
        let mut one = row(PLAIN_RULE, "src/a.rs", 4, "medium");
        one.detail = "The value is not checked.".to_string();
        let t = triaged::triaged_beside(&[other], vec![one], |report| {
            report.provenance.audited_rule_ids = [PLAIN_RULE, FLOOR_RULE, CRITICAL_RULE]
                .map(str::to_string)
                .to_vec();
            for repo in [triaged::REPO, other] {
                for rule in [FLOOR_RULE, CRITICAL_RULE] {
                    let tier = RuleTier::ExternalTool;
                    report
                        .ledger
                        .record_rule(repo, rule, tier, true, None, 1, 0);
                }
            }
            // As the inspection leaves it: a note, and a mark on the rule of the check.
            report
                .ledger
                .note_unfinished_check(FLOOR_RULE, other, format!("the {what}"));
            report.coverage_notes.push(CoverageNote {
                tool: "unfinished-checks".to_string(),
                message: format!(
                    "The {what}. A problem of its kind in there may be missing from this report."
                ),
                repo: Some(other.to_string()),
                tool_failed: false,
            });
        });
        let files = t.package().await.unwrap_or_else(|e| panic!("{other}: {e}"));

        let sheet = triaged::sheet(&files, "Not checked");
        let of_kind = |kind: &str| -> Vec<String> {
            let rows = sheet.iter().filter(|r| r.iter().any(|c| c == kind));
            rows.map(|r| r.join(" | ")).collect()
        };
        let told = of_kind("Check did not finish on every file");
        assert_eq!(told.len(), 1, "{sheet:#?}");
        assert!(
            told[0].contains(&format!("In {named}: The {what}.")),
            "{told:?}"
        );
        assert!(of_kind("Tool did not run").is_empty(), "{sheet:#?}");
        let reason = format!("{named}: the {what}");
        assert!(
            sheet
                .iter()
                .any(|r| r.contains(&reason) && r.iter().any(|c| c == FLOOR_RULE)),
            "{sheet:#?}"
        );

        let coverage: Value = serde_json::from_slice(&files["json/coverage.json"]).unwrap();
        let of = |rule: &str| {
            let rows = coverage.as_array().unwrap();
            rows.iter().find(|r| r["rule_id"] == rule).unwrap().clone()
        };
        assert_eq!(of(FLOOR_RULE)["result"], "partly_checked");
        assert_eq!(of(FLOOR_RULE)["not_fully_checked"], true);
        assert_eq!(of(CRITICAL_RULE)["result"], "clean");
        assert_eq!(of(CRITICAL_RULE)["not_fully_checked"], false);

        let pdf: String = triaged::pdf_text(&files).split_whitespace().collect();
        let squeezed: String = format!("In {named}: The {what}.")
            .split_whitespace()
            .collect();
        assert!(pdf.contains(&squeezed), "{named}: {pdf}");
    }
}

/// Two gaps of one rule at once: its check did not finish on a file, and the answer of its group
/// review could be read only in part. The client reads the first one and not the second, which is
/// for the reviewer: on the screen and in the package of their own.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_review_read_in_part_is_for_the_reviewer_and_an_unfinished_check_for_the_client() {
    const FLAG: &str =
        "The group review of this rule could be read only in part: 3 places stay as \
                        they were grouped before";
    const WHAT: &str =
        "the Semgrep check taint-xss-js ran out of time and did not finish on src/z.ts";
    let mut one = row(FLOOR_RULE, "src/a.rs", 4, "high");
    one.detail = "The value is not checked.".to_string();
    let t = triaged::triaged_with(vec![one], |report| {
        report.provenance.audited_rule_ids = [FLOOR_RULE, CRITICAL_RULE].map(String::from).into();
        let ledger = &mut report.ledger;
        for (rule, found) in [(FLOOR_RULE, 1), (CRITICAL_RULE, 0)] {
            let tier = RuleTier::ExternalTool;
            ledger.record_rule(triaged::REPO, rule, tier, true, None, 2, found);
            ledger.note_unfinished_check(rule, triaged::REPO, WHAT.to_string());
        }
        ledger.record_runner_notes(vec![format!(
            "group review: the reply about the rule {FLOOR_RULE} (rule:{FLOOR_RULE}) could be read \
             only in part. What could not be read was left out (a group without members); 3 of its \
             3 site(s) keep the placement the grouping gave them"
        )]);
    })
    .reopened(|report| {
        let nodes = report["tree"]["nodes"].as_array_mut().unwrap();
        let rule = nodes.iter_mut().find(|n| n["level"] == "rule").unwrap();
        rule["flags"] = json!(["read_in_part:3"]);
    });
    assert!(t.get("/review/tree").await.to_string().contains(FLAG));
    let key = t.row_at("src/a.rs").await.site_key;
    t.decide(json!("site"), &key, "confirmed", "seen").await;

    let client = t.package().await.unwrap();
    let coverage: Value = serde_json::from_slice(&client["json/coverage.json"]).unwrap();
    for rule in coverage.as_array().unwrap() {
        assert_eq!(rule["not_fully_checked"], true, "{rule}");
        assert_ne!(rule["result"], "clean", "{rule}");
    }
    assert_eq!(coverage.as_array().unwrap().len(), 2, "{coverage}");
    let not_checked = triaged::sheet(&client, "Not checked");
    let because = |rule: &str| {
        let mut rows = not_checked.iter();
        rows.any(|r| r.iter().any(|c| c == rule) && r.iter().any(|c| c.contains(WHAT)))
    };
    assert!(
        because(FLOOR_RULE) && because(CRITICAL_RULE),
        "{not_checked:#?}"
    );
    for name in client.keys() {
        let text = triaged::text_of(&client, name).to_lowercase();
        for word in [
            "only in part",
            "read_in_part",
            "placement the grouping",
            "grouped before",
        ] {
            assert!(!text.contains(word), "{word} in {name}");
        }
    }

    // The package of the operator's own project.
    t.state
        .projects()
        .set_client_engagement(&t.project_id, false, false)
        .unwrap();
    let own = t.package().await.unwrap();
    let grouped = triaged::sheet(&own, "How problems were grouped");
    assert!(grouped.iter().flatten().any(|c| c == FLAG), "{grouped:#?}");
}

/// Texts of the client's that read like a note of ours stay whole, a note of ours goes however its
/// line wraps, and neither stops the export.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_quoted_text_of_the_clients_stays_and_our_own_notes_go_however_they_wrap() {
    let kept = [
        "The heading \"Homework (problem 3)\" is shown twice on the page.",
        "The label says 'Homework (problem 3)' on every page.",
        "The label says [Grounded to earth, see plate and nothing stops the reader here. The last \
         sentence matters.",
        "The build runs no tests. This check has not yet been added to the CI pipeline.",
    ];
    let cut = [
        (
            "The total (problem  4) is sent on.",
            "The total is sent on.",
        ),
        (
            "The total (problem\n4) is sent on.",
            "The total is sent on.",
        ),
        (
            "The secret is logged. [Grounded to SEC-LOGS-1. The last sentence matters.",
            "The secret is logged. The last sentence matters.",
        ),
    ];
    let texts: Vec<(&str, &str)> = kept.map(|t| (t, t)).into_iter().chain(cut).collect();
    let path = |i: usize| format!("src/text_{i}.rs");
    let rows = texts.iter().enumerate().map(|(i, (written, _))| {
        let mut f = row(PLAIN_RULE, &path(i), 4, "medium");
        f.detail = (*written).to_string();
        f
    });
    let files = triaged(rows.collect()).package().await.unwrap();
    for (i, (_, printed)) in texts.iter().enumerate() {
        let row = json_row(&files, &path(i));
        let said = format!(
            "{} {}",
            row["headline"].as_str().unwrap(),
            row["detail"].as_str().unwrap()
        );
        assert!(said.contains(printed), "{printed}: {said}");
    }
}
