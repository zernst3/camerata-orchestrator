#![allow(clippy::unwrap_used)]
//! The client package states each problem, decision, text and date as the reviewer left them.
//! Every test drives the server's own routes over a made-up project on disk and reads the package
//! back.

#[path = "common/triaged.rs"]
mod triaged;

use serde_json::{json, Value};
use triaged::{
    dependency, inspection_json, json_row, pdf_text, row, row_of_the_ai, sheet, text_of, triaged,
    Files, Triaged, FLOOR_RULE, PLAIN_RULE, WORDED_RULE,
};

const UNDECIDED: &str = "Reported by the inspection, not individually reviewed";
const EDITED: &str = "Reviewed and edited by the reviewer, no decision made";
const MEANING: &str = "The inspection reported it, and no reviewer has confirmed it, ruled it out \
                       or decided it in any other way.";

/// The rows of a sheet as maps from its header, which is the first row that has `File`.
fn rows_of(files: &Files, name: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let grid = sheet(files, name);
    let at = grid
        .iter()
        .position(|r| r.iter().any(|c| c == "File" || c == "Advisory"))
        .unwrap_or_else(|| panic!("{name} has no header: {grid:?}"));
    let head = grid[at].clone();
    grid[at + 1..]
        .iter()
        .map(|r| head.iter().cloned().zip(r.iter().cloned()).collect())
        .collect()
}

fn sheet_row(files: &Files, name: &str, file: &str) -> std::collections::BTreeMap<String, String> {
    rows_of(files, name)
        .into_iter()
        .find(|r| r["File"].contains(file))
        .unwrap_or_else(|| panic!("{file} is not on {name}"))
}

async fn edit(t: &Triaged, path: &str, field: &str, new: &str, reason: &str) {
    let key = t.row_at(path).await.site_key;
    t.post(
        "/edits",
        json!({ "key": key, "field": field, "new": new, "reason": reason, "by": "reviewer" }),
    )
    .await;
}

// ── 2. two problems of one rule at one line ───────────────────────────────────────────────

/// The reviewer renames a problem and adds a second one of the same rule at the same line. Both
/// stand in every file, and the one they renamed leads in the table and in the package.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_finding_added_beside_one_of_its_rule_and_line_hides_neither() {
    let t = triaged(vec![row_of_the_ai(WORDED_RULE, "src/two.rs", 4, "medium")]);
    edit(
        &t,
        "src/two.rs",
        "headline",
        "The first problem, renamed",
        "clearer",
    )
    .await;
    t.post(
        "/added-findings",
        json!({
            "repo": triaged::REPO, "path": "src/two.rs", "line": 4, "rule_id": WORDED_RULE,
            "severity": "medium", "snippet": "load(\"src/two.rs\", 4)",
            "headline": "The second problem, added",
            "detail": "What the reviewer saw beside the first.",
            "kind": { "kind": "defect" }, "reason": "missed", "by": "reviewer"
        }),
    )
    .await;

    let table = t.table().await;
    assert_eq!(table.len(), 2);
    let lead = table.iter().find(|r| r.carried_by.is_none()).unwrap();
    assert_eq!(
        lead.headline, "The first problem, renamed",
        "the table's lead"
    );

    let files = t.package().await.unwrap();
    let place = sheet_row(&files, "All problems", "src/two.rs");
    assert!(
        place["Problem"].starts_with("The first problem, renamed"),
        "{place:?}"
    );
    assert!(
        place["Problem"].contains("The second problem, added"),
        "{place:?}"
    );
    assert!(
        place["More detail"].contains("What the reviewer saw beside the first."),
        "{place:?}"
    );
    assert!(
        place["More detail"].contains("is not checked")
            || place["More detail"].contains("The caller passes it on"),
        "{place:?}"
    );
    assert!(
        place["Decision so far"].starts_with("1 of 2 problems added by the reviewer"),
        "{place:?}"
    );
    for file in ["json/all-findings.json", "csv/all-findings.csv"] {
        let text = text_of(&files, file);
        assert!(text.contains("The first problem, renamed"), "{file}");
        assert!(text.contains("The second problem, added"), "{file}");
    }
}

/// The more severe of the two leads, also when it is the one the reviewer added.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_more_severe_added_finding_leads_and_names_the_other() {
    let t = triaged(vec![row(PLAIN_RULE, "src/two.rs", 4, "low")]);
    edit(
        &t,
        "src/two.rs",
        "headline",
        "The first problem, renamed",
        "clearer",
    )
    .await;
    t.post(
        "/added-findings",
        json!({
            "repo": triaged::REPO, "path": "src/two.rs", "line": 4, "rule_id": PLAIN_RULE,
            "severity": "medium", "snippet": "load(\"src/two.rs\", 4)",
            "headline": "The second problem, added", "detail": "Seen beside the first.",
            "kind": { "kind": "defect" }, "reason": "missed", "by": "reviewer"
        }),
    )
    .await;
    let place = sheet_row(&t.package().await.unwrap(), "All problems", "src/two.rs");
    assert!(
        place["Problem"].starts_with("The second problem, added"),
        "{place:?}"
    );
    assert!(
        place["Problem"].contains("Also here (low): The first problem, renamed"),
        "{place:?}"
    );
}

// ── 3. Needs a decision ───────────────────────────────────────────────────────────────────

/// Two problems no published standard backs, so each waits for the reviewer. The one they confirmed
/// leaves the list, the other stays, and no file claims that every unsure problem was decided.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_decided_problem_leaves_needs_a_decision_and_the_claim_follows_the_rows() {
    let found_by_the_ai = |path| {
        let mut f = row(PLAIN_RULE, path, 4, "medium");
        f.confidence = Some("high".to_string());
        f
    };
    let t = triaged(vec![
        found_by_the_ai("src/seen.rs"),
        found_by_the_ai("src/open.rs"),
    ]);
    let seen = t.row_at("src/seen.rs").await.site_key;
    t.decide(json!("site"), &seen, "confirmed", "read it").await;

    let files = t.package().await.unwrap();
    let waiting: Vec<String> = rows_of(&files, "Needs a decision")
        .iter()
        .map(|r| r["File"].clone())
        .collect();
    assert_eq!(waiting, ["src/open.rs"]);
    let decided = sheet_row(&files, "All problems", "src/seen.rs");
    assert_eq!(decided["Needs a decision"], "", "{decided:?}");
    let review = &inspection_json(&files)["counts"]["review"];
    assert_eq!(review["every_major_and_unsure_decided"], false, "{review}");
    assert_eq!(review["waiting_for_a_decision"], 1, "{review}");
    let pdf = pdf_text(&files);
    assert!(
        !pdf.contains("was also shown to the reviewer and decided"),
        "{pdf}"
    );
    assert!(
        pdf.contains("1 place still waits for a reviewer's decision"),
        "{pdf}"
    );

    let open = t.row_at("src/open.rs").await.site_key;
    t.decide(json!("site"), &open, "confirmed", "read it too")
        .await;
    let files = t.package().await.unwrap();
    let review = &inspection_json(&files)["counts"]["review"];
    assert_eq!(review["every_major_and_unsure_decided"], true, "{review}");
    assert_eq!(review["waiting_for_a_decision"], 0, "{review}");
}

// ── 4. undecided ──────────────────────────────────────────────────────────────────────────

/// A problem, a dependency and a convention nobody decided read the same in every file, with the
/// one sentence that explains it and the counts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn what_nobody_decided_has_one_wording_in_every_file() {
    let mut convention = row(PLAIN_RULE, "src/way.rs", 3, "low");
    convention.kind = serde_json::from_value(json!({
        "kind": "convention_observed", "convention_option_id": "o",
        "convention_label": "Names say what a value is for", "exception_count": 0
    }))
    .unwrap();
    let t = triaged(vec![
        row(PLAIN_RULE, "src/open.rs", 4, "medium"),
        row(PLAIN_RULE, "src/seen.rs", 4, "medium"),
        convention,
        dependency("left-pad", "1.0.0", "CVE-2026-0001"),
    ]);
    let seen = t.row_at("src/seen.rs").await.site_key;
    t.decide(json!("site"), &seen, "confirmed", "read it").await;
    let files = t.package().await.unwrap();

    assert_eq!(
        sheet_row(&files, "All problems", "src/open.rs")["Decision so far"],
        UNDECIDED
    );
    assert_eq!(
        sheet_row(&files, "All problems", "src/seen.rs")["Decision so far"],
        "Confirmed by the reviewer"
    );
    for name in ["Fix plan", "Your conventions", "Dependencies"] {
        let grid = sheet(&files, name);
        assert!(
            grid.iter().flatten().any(|c| c.contains(UNDECIDED)),
            "{name}: {grid:?}"
        );
    }
    let open = json_row(&files, "src/open.rs");
    assert_eq!(open["disposition_kind"], UNDECIDED);
    assert!(open["disposition_label"]
        .as_str()
        .unwrap()
        .starts_with(UNDECIDED));
    let counts = &inspection_json(&files)["counts"]["review"]["not_individually_reviewed"];
    assert_eq!(
        *counts,
        json!({
            "problems": 1, "dependencies": 1, "conventions": 1,
            "state": UNDECIDED, "meaning": MEANING
        })
    );
    let said = format!("{UNDECIDED}: 1 problem, 1 dependency advisory and 1 convention. {MEANING}");
    let pdf = pdf_text(&files);
    assert!(pdf.contains(&said), "{pdf}");
    let start: Vec<String> = sheet(&files, "Start here").into_iter().flatten().collect();
    assert!(start.iter().any(|c| c.contains(&said)), "{start:?}");
    let glossary: Vec<String> = sheet(&files, "Glossary").into_iter().flatten().collect();
    assert!(glossary.iter().any(|c| c == UNDECIDED), "{glossary:?}");
    assert!(glossary.iter().any(|c| c.contains(MEANING)), "{glossary:?}");
    // No file says it in another way.
    for name in files
        .keys()
        .filter(|n| n.ends_with(".json") || n.ends_with(".csv"))
    {
        let text = text_of(&files, name);
        for old in ["Unresolved", "\"Open\"", "Open (recommended"] {
            assert!(!text.contains(old), "{name} still says {old}");
        }
    }
}

/// The reviewer edits the title of one problem and the rule of another and decides neither. A
/// person read both, so no file says that they were not reviewed. Both still count as undecided, on
/// their own.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_the_reviewer_edited_and_did_not_decide_has_words_of_its_own() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/title.rs", 4, "medium"),
        row(PLAIN_RULE, "src/rule.rs", 4, "medium"),
        row(PLAIN_RULE, "src/untouched.rs", 4, "medium"),
    ]);
    edit(&t, "src/title.rs", "headline", "A clearer title", "clearer").await;
    edit(&t, "src/rule.rs", "rule_id", WORDED_RULE, "fits better").await;
    let files = t.package().await.unwrap();

    for (file, reviewed, decision) in [
        ("src/title.rs", "Yes", EDITED),
        ("src/rule.rs", "Yes", EDITED),
        ("src/untouched.rs", "", UNDECIDED),
    ] {
        let cells = sheet_row(&files, "All problems", file);
        assert_eq!(cells["Reviewed in person"], reviewed, "{file}");
        assert_eq!(cells["Decision so far"], decision, "{file}");
        let row = json_row(&files, file);
        assert_eq!(row["disposition_kind"], decision, "{file}");
        let label = row["disposition_label"].as_str().unwrap();
        assert!(
            label.starts_with(&format!("{decision} (")),
            "{file}: {label}"
        );
    }
    let review = &inspection_json(&files)["counts"]["review"];
    assert_eq!(review["reviewed_in_person"], 2);
    assert_eq!(review["edited_not_decided"]["problems"], 2);
    assert_eq!(review["edited_not_decided"]["state"], EDITED);
    assert_eq!(review["not_individually_reviewed"]["problems"], 1);
    // The words and both counts stand in the report and on Start here, the words in the Fix plan
    // and the Glossary.
    let start = sheet(&files, "Start here").concat().join("\n");
    for text in [pdf_text(&files), start] {
        assert!(text.contains(&format!("{EDITED}: 2 problems. ")), "{text}");
        assert!(
            text.contains(&format!("{UNDECIDED}: 1 problem. ")),
            "{text}"
        );
    }
    let plan = sheet(&files, "Fix plan").concat();
    assert!(plan.iter().any(|c| c.contains(EDITED)), "{plan:?}");
    let glossary = sheet(&files, "Glossary").concat();
    assert!(glossary.iter().any(|c| c == EDITED), "{glossary:?}");
}

/// An edit is no decision: a high problem the reviewer edited still waits for one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edit_is_no_decision() {
    let t = triaged(vec![row(FLOOR_RULE, "src/high.rs", 4, "high")]);
    edit(&t, "src/high.rs", "headline", "A clearer title", "clearer").await;
    assert_eq!(t.gate().await.held.len(), 1);
    assert!(t.package().await.is_err());
}

// ── 6. changed texts, and why a severity changed ──────────────────────────────────────────

/// A headline, an explanation and a fix, each changed in the wording window: no file keeps the old text, and every file that carries the text has the new one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_text_changed_for_the_client_is_changed_in_every_file() {
    let mut f = row(FLOOR_RULE, "src/words.rs", 4, "high");
    f.detail = "The login is fully compliant \u{2014} Our certified check passes it.".to_string();
    f.fix_specific = Some("Use the audited and approved check.".to_string());
    let t = triaged(vec![f]);
    let key = t.row_at("src/words.rs").await.site_key;
    t.decide(json!("site"), &key, "confirmed", "read it").await;
    let changes = [
        ("The login is fully compliant", "The login skips a check"),
        (
            "Our certified check passes it.",
            "The check lets it through.",
        ),
        (
            "Use the audited and approved check.",
            "Call the shared check.",
        ),
    ];
    let texts: Vec<Value> = changes
        .iter()
        .map(|(shown, new)| json!({ "shown": shown, "new": new }))
        .collect();
    t.post("/client-texts", json!({ "texts": texts, "by": "reviewer" }))
        .await;

    let files = t.package().await.unwrap();
    let mut left = Vec::new();
    for name in files.keys() {
        let text = text_of(&files, name);
        for (old, _) in changes {
            if text.contains(old) {
                left.push(format!("{name}: {old}"));
            }
        }
    }
    assert!(left.is_empty(), "{left:#?}");
    let all = json_row(&files, "src/words.rs").to_string();
    let pdf = pdf_text(&files);
    for (_, new) in changes {
        assert!(all.contains(new), "{new}: {all}");
        assert!(
            text_of(&files, "csv/all-findings.csv").contains(new),
            "{new}"
        );
    }
    assert!(pdf.contains(changes[0].1), "{pdf}");
}

/// "Why the severity changed" gives the reviewer's reason. (One without a reason, which only an
/// older program could save, reads "Changed by the reviewer": the unit test.)
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_severity_the_reviewer_changed_says_why() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/why.rs", 4, "medium"),
        row(PLAIN_RULE, "src/same.rs", 4, "medium"),
    ]);
    edit(
        &t,
        "src/why.rs",
        "severity",
        "low",
        "Only staff can reach it.",
    )
    .await;
    let files = t.package().await.unwrap();
    for (path, why) in [
        ("src/why.rs", "Only staff can reach it."),
        ("src/same.rs", ""),
    ] {
        assert_eq!(
            sheet_row(&files, "All problems", path)["Why the severity changed"],
            why,
            "{path}"
        );
        assert_eq!(
            json_row(&files, path)["severity_adjustments"]
                .as_str()
                .unwrap_or(""),
            why,
            "{path}"
        );
    }
}

// ── 7. dates ──────────────────────────────────────────────────────────────────────────────

/// The inspection ran in November, the package is made today: each date stands under its name.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_package_states_when_it_was_inspected_and_when_it_was_made() {
    let t = triaged(vec![row(PLAIN_RULE, "src/open.rs", 4, "medium")]);
    let before = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let files = t.package().await.unwrap();
    let after = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let cover = &inspection_json(&files)["provenance"];
    let made = cover["package_made_on"].as_str().unwrap().to_string();
    assert!(
        made.starts_with(&before) || made.starts_with(&after),
        "{made}"
    );
    let pdf = pdf_text(&files);
    assert!(pdf.contains("Inspected on 2026-11-02 10:05 UTC"), "{pdf}");
    assert!(pdf.contains(&format!("Package made on {made}")), "{pdf}");
    assert!(!pdf.contains("sealed"), "{pdf}");
    let start = sheet(&files, "Start here");
    for (label, date) in [
        ("Inspected on", "2026-11-02 10:05 UTC"),
        ("Package made on", made.as_str()),
    ] {
        assert!(
            start
                .iter()
                .any(|r| r.first().is_some_and(|c| c == label) && r.iter().any(|c| c == date)),
            "{label}: {start:?}"
        );
    }
    let manifest: Value =
        serde_json::from_slice(&files[camerata_api_types::package_paths::MANIFEST_JSON]).unwrap();
    assert_eq!(manifest["inspection"]["package_made_on"], made.as_str());
    assert_eq!(
        manifest["inspection"]["inspection_date"],
        "2026-11-02 10:05 UTC"
    );
}

// ── 8. what a client reads of a reason ────────────────────────────────────────────────────

/// A group confirmed without a reason passes the gate, and its record says that none was recorded.
/// Its undo and "Apply to them too" work without one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_confirmed_without_a_reason_ships_and_its_record_says_so() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/one.rs", 4, "high"),
        row(PLAIN_RULE, "src/two.rs", 4, "medium"),
        row(PLAIN_RULE, "src/own.rs", 4, "medium"),
    ]);
    let own = t.row_at("src/own.rs").await;
    t.decide(json!("site"), &own.site_key, "tech_debt_later", "")
        .await;
    let group = own.group_path[2].clone();
    let confirm = || t.decide(json!({ "node": group }), "", "confirmed", "");

    let first = confirm().await;
    let id = first["decision"]["id"].as_str().unwrap().to_string();
    t.post(&format!("/decisions/{id}/revoke"), json!({})).await;
    assert!(t.row_at("src/one.rs").await.decision.is_none());

    let done = confirm().await;
    let id = done["decision"]["id"].as_str().unwrap().to_string();
    assert_eq!(done["kept"].as_array().unwrap().len(), 1, "{done}");
    t.post(
        &format!("/decisions/{id}/apply-to-kept"),
        json!({ "seen": done["kept"] }),
    )
    .await;

    let files = t.package().await.expect("the gate lets it through");
    for path in ["src/one.rs", "src/two.rs", "src/own.rs"] {
        let label = json_row(&files, path)["disposition_label"].to_string();
        assert!(label.contains("Confirmed by the reviewer"), "{label}");
    }
    let file: Value = serde_json::from_slice(&files["json/decisions.json"]).unwrap();
    let records = file["decisions"].as_array().unwrap();
    let live = |d: &&Value| d["id"] == id.as_str() || d["inherited_from"] == id.as_str();
    let of_the_group: Vec<&Value> = records.iter().filter(live).collect();
    assert_eq!(of_the_group.len(), 4, "the group and its three rows");
    for d in of_the_group {
        assert_eq!(d["has_reason"], false, "{d}");
        assert_eq!(d["reason"], "", "{d}");
    }
}

/// What the reason field of each decision says about its reader (`triage::reason_placeholder`): the
/// client reads the reason of a False positive and that of an Ignored, also before they accept the
/// risk. Those of Confirm, Tech debt and Merge are in no file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_client_reads_the_reasons_of_false_positive_and_ignored_and_no_other() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
        row(PLAIN_RULE, "src/c.rs", 4, "medium"),
        row(PLAIN_RULE, "src/d.rs", 4, "medium"),
        row(PLAIN_RULE, "src/e.rs", 4, "medium"),
        row(PLAIN_RULE, "src/f.rs", 4, "medium"),
    ]);
    let into = t.row_at("src/a.rs").await.site_key;
    for (path, state, reason) in [
        ("src/a.rs", json!("confirmed"), "Reason amber"),
        ("src/b.rs", json!("tech_debt_later"), "Reason birch"),
        ("src/c.rs", json!("tech_debt_now"), "Reason cedar"),
        ("src/d.rs", json!({ "merged_into": into }), "Reason dune"),
        ("src/e.rs", json!("ignored"), "Reason ember"),
        ("src/f.rs", json!("false_positive"), "Reason fjord"),
    ] {
        let key = t.row_at(path).await.site_key;
        t.post(
            "/decisions",
            json!({ "scope": "site", "key": key, "state": state, "reason": reason }),
        )
        .await;
    }
    let files = t.package().await.unwrap();
    let read_in = |words: &str| -> Vec<&String> {
        let names = files.keys();
        names
            .filter(|name| text_of(&files, name).contains(words))
            .collect()
    };
    for own in [
        "Reason amber",
        "Reason birch",
        "Reason cedar",
        "Reason dune",
    ] {
        assert!(read_in(own).is_empty(), "{own}: {:?}", read_in(own));
    }
    for client in ["Reason ember", "Reason fjord"] {
        assert!(!read_in(client).is_empty(), "{client} is in no file");
    }
    let ignored = json_row(&files, "src/e.rs")["disposition_label"].to_string();
    assert!(
        ignored.contains("Needs client confirmation") && ignored.contains("Reason ember"),
        "{ignored}"
    );
}
