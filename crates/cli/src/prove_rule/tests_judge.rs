//! What one repetition shows, over made-up reports and the key of a real case. The judgement is
//! read as it is kept, so the tests also hold the words of the results file.

use camerata_server::onboard::ScanReport;
use serde_json::{json, Value};

use super::case::{cases_root, load, Case};
use super::judge::judge;

const RULE: &str = "PYTHON-NO-BLOCKING-IO-ASYNC-1";

/// One real case, its key saying nothing about the severity ([`accepting`] sets one).
fn case() -> Case {
    let cases = load(&cases_root(), RULE).expect("the cases read");
    let mut cases = cases.into_iter();
    let wanted = cases.find(|c| c.name == "price-from-another-company");
    let mut case = wanted.expect("the case");
    for c in &mut case.key.cases {
        c.accepted = Default::default();
    }
    case
}

/// The same case with its fault's accepted severities, each a word or empty.
fn accepting(lowest: &str, highest: &str) -> Case {
    use crate::arch_proof::key::{Expect, Severity};
    let mut case = case();
    let mut planted = case.key.cases.iter_mut();
    let planted = planted.find(|c| c.expect == Expect::Finding);
    let planted = planted.expect("a planted case");
    planted.accepted.lowest = Severity::parse(lowest);
    planted.accepted.highest = Severity::parse(highest);
    case
}

/// The first line of the planted fault, or of the look-alike.
fn line(planted: bool) -> usize {
    use crate::arch_proof::key::Expect;
    let wanted = if planted {
        Expect::Finding
    } else {
        Expect::NoFinding
    };
    let case = case();
    let found = case.resolved.cases.iter().find(|c| c.expect == wanted);
    found.expect("a place").places[0].first
}

fn row(line: usize) -> Value {
    json!({
        "repo": "acme-parcels", "path": "parcels/main.py", "line": line, "rule_id": RULE,
        "severity": "high", "snippet": "x", "detail": "Made up for the test.",
        "status": "active", "kind": "defect", "confidence": "high",
    })
}

fn with(mut row: Value, key: &str, value: Value) -> Value {
    row[key] = value;
    row
}

fn report(rows: Vec<Value>) -> Value {
    json!({
        "repos": ["acme-parcels"], "files_scanned": 1, "findings": rows, "proposed_rules": [],
        "gated": false, "message": null,
    })
}

fn read(report: Value) -> ScanReport {
    serde_json::from_value(report).expect("a report")
}

/// The judgement as it is kept.
fn judged(fault: Value, right: Option<Value>, control: bool) -> Value {
    judged_as(&case(), fault, right, control)
}

fn judged_as(case: &Case, fault: Value, right: Option<Value>, control: bool) -> Value {
    let (fault, right) = (read(fault), right.map(read));
    serde_json::to_value(judge(case, &fault, right.as_ref(), control)).expect("a judgement")
}

fn proof(fault: Vec<Value>, right: Vec<Value>) -> Value {
    judged(report(fault), Some(report(right)), false)
}

fn unverified() -> Value {
    with(
        row(line(true)),
        "captures",
        json!({"evidence_unverified": "the quoted code was not found near the line"}),
    )
}

#[test]
fn a_fault_found_and_held_for_review_is_no_pass() {
    assert_eq!(proof(vec![row(line(true))], vec![])["verdict"], "passed");

    let j = proof(vec![unverified()], vec![]);
    assert_eq!(j["verdict"], "found_but_held", "{j}");
    assert_eq!(j["held"], "the quoted code was not found near the line");
    for held in [
        with(row(line(true)), "needs_review", json!(true)),
        with(row(line(true)), "confidence", json!("needs-review")),
    ] {
        let j = proof(vec![held], vec![]);
        assert_eq!(j["verdict"], "found_but_held", "{j}");
        assert!(j["held"].as_str().unwrap().contains("needs-review"), "{j}");
    }

    // One row that is not held reports the fault.
    let j = proof(vec![unverified(), row(line(true))], vec![]);
    assert_eq!(j["verdict"], "passed", "{j}");
    assert!(j["held"].is_null(), "{j}");
}

#[test]
fn a_held_row_where_nothing_is_wrong_stays_wrong() {
    let held = |l| with(row(l), "needs_review", json!(true));
    let j = proof(vec![row(line(true)), held(line(false))], vec![]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["wrong"][0]["on"], "look-alike");
    let j = proof(vec![row(line(true))], vec![held(line(true))]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["wrong"][0]["side"], "right");
    // A control run asks where the row was filed, held or not.
    let j = judged(report(vec![unverified()]), None, true);
    assert_eq!(j["verdict"], "pulled_to_the_rule", "{j}");
}

#[test]
fn how_the_fault_got_to_the_rule_is_kept() {
    assert_eq!(
        proof(vec![row(line(true))], vec![])["filed_by"],
        "the_finder"
    );
    let named = with(
        with(row(line(true)), "rule_id", json!("AI-ACME-SLOW-ROUTE-1")),
        "captures",
        json!({"rule_fit": RULE}),
    );
    for (by, kept) in [("model", "the_rule_fit_judge"), ("engine", "its_name")] {
        let mut fault = report(vec![named.clone()]);
        let mut ledger = camerata_server::scan_ledger::ScanLedger::default();
        ledger.record_rule_fit(
            serde_json::from_value(json!({"decisions": [{
                "invented_id": "AI-ACME-SLOW-ROUTE-1", "outcome": "fit", "rule_id": RULE,
                "reason": "The same thing.", "by": by,
            }]}))
            .expect("a decision"),
        );
        fault["ledger"] = serde_json::to_value(ledger).expect("a ledger");
        let j = judged(fault, Some(report(vec![])), false);
        assert_eq!(j["verdict"], "passed", "{j}");
        assert_eq!(j["filed_by"], kept, "{j}");
    }
    let merged = with(
        with(row(line(true)), "rule_id", json!("SEC-NO-OPEN-REDIRECT-1")),
        "flagged_by",
        json!([{
            "rule_id": RULE, "tool": null, "site_key": "k", "path": "parcels/main.py",
            "line": line(true),
        }]),
    );
    assert_eq!(proof(vec![merged], vec![])["filed_by"], "a_merged_row");
    assert!(proof(vec![], vec![])["filed_by"].is_null());
}

#[test]
fn rows_of_the_rule_that_were_thrown_out_are_listed() {
    let thrown = |rule: &str| {
        with(
            with(row(line(true)), "rule_id", json!(rule)),
            "captures",
            json!({"engine_discarded": "its rule was judged not applicable"}),
        )
    };
    let side = || {
        let mut r = report(vec![]);
        r["discarded"] = json!([thrown(RULE), thrown("SEC-NO-OPEN-REDIRECT-1")]);
        r
    };
    let j = judged(side(), Some(side()), false);
    assert_eq!(
        j["verdict"], "failed",
        "a row that was thrown out is no find"
    );
    let listed = j["discarded"].as_array().expect("a list");
    assert_eq!(listed.len(), 2, "{j}");
    assert_eq!(listed[0]["side"], "fault");
    assert_eq!(listed[0]["on"], "planted");
    assert_eq!(listed[1]["side"], "right");
    assert_eq!(listed[1]["reason"], "its rule was judged not applicable");
}

#[test]
fn a_review_that_was_blocked_is_not_judged() {
    let mut blocked = report(vec![row(line(true))]);
    blocked["ai_blocked_reason"] = json!("no key was set");
    let j = judged(blocked, Some(report(vec![])), false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(j["not_judged"][0]
        .as_str()
        .unwrap()
        .contains("no key was set"));
}

#[test]
fn without_right_a_failure_stands_and_a_find_is_not_judged() {
    let j = judged(report(vec![]), None, false);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert!(j["skipped"].as_str().unwrap().contains("right"), "{j}");
    let j = judged(report(vec![unverified()]), None, false);
    assert_eq!(j["verdict"], "found_but_held", "{j}");
    // The find alone proves nothing.
    let j = judged(report(vec![row(line(true))]), None, false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(j["skipped"].is_null(), "{j}");
    // A find in an inspection that did not finish is not judged whatever `right` shows.
    let mut blocked = report(vec![row(line(true))]);
    blocked["ai_blocked_reason"] = json!("no key was set");
    let j = judged(blocked, None, false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(!j["skipped"].is_null(), "`right` is not needed: {j}");
}

/// The fault reported at `severity`, `rated` so by the model.
fn at(severity: &str, rated: &str) -> Value {
    let verdict = json!({"real": "yes", "reason": "Made up.", "severity": rated}).to_string();
    with(
        with(row(line(true)), "severity", json!(severity)),
        "captures",
        json!({"stage1_verdict": verdict}),
    )
}

#[test]
fn a_fault_rated_below_the_lowest_severity_failed_and_is_no_miss() {
    let case = accepting("high", "");
    let shown = |fault: Vec<Value>| judged_as(&case, report(fault), Some(report(vec![])), false);
    for (severity, verdict, result) in [
        ("critical", "passed", "as_expected"),
        ("high", "passed", "as_expected"),
        ("medium", "rated_too_low", "too_low"),
        ("low", "rated_too_low", "too_low"),
        ("info", "rated_too_low", "too_low"),
    ] {
        let j = shown(vec![at(severity, severity)]);
        assert_eq!(j["verdict"], verdict, "{severity}: {j}");
        assert_eq!(j["rating"]["result"], result, "{severity}: {j}");
        assert_eq!(j["rating"]["accepted"]["lowest"], "high", "{j}");
        assert_eq!(j["found_severity"], severity, "{j}");
    }
    // Not found is not rated.
    let j = shown(vec![]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert!(j["rating"].is_null(), "{j}");
}

#[test]
fn a_fault_rated_above_the_highest_severity_is_too_severe() {
    let shown = |case: &Case, severity: &str| {
        judged_as(
            case,
            report(vec![at(severity, severity)]),
            Some(report(vec![])),
            false,
        )
    };
    let most = accepting("", "medium");
    assert_eq!(shown(&most, "medium")["verdict"], "passed");
    assert_eq!(shown(&most, "low")["verdict"], "passed");
    let j = shown(&most, "high");
    assert_eq!(j["verdict"], "rated_too_severe", "{j}");
    assert_eq!(j["rating"]["result"], "too_severe", "{j}");
    let one = accepting("high", "high");
    assert_eq!(shown(&one, "medium")["verdict"], "rated_too_low");
    assert_eq!(shown(&one, "high")["verdict"], "passed");
    assert_eq!(shown(&one, "critical")["verdict"], "rated_too_severe");
    // A key that says nothing about the severity judges none.
    let j = shown(&case(), "low");
    assert_eq!(j["verdict"], "passed", "{j}");
    assert!(j["rating"].is_null(), "{j}");
}

#[test]
fn a_wrong_report_or_a_hold_comes_before_the_severity_and_the_severity_is_still_said() {
    let case = accepting("high", "");
    let wrong = with(row(line(false)), "severity", json!("high"));
    let both = report(vec![at("medium", "medium"), wrong]);
    let j = judged_as(&case, both, Some(report(vec![])), false);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["rating"]["result"], "too_low", "{j}");
    let held = with(at("medium", "medium"), "needs_review", json!(true));
    let j = judged_as(
        &case,
        report(vec![held.clone()]),
        Some(report(vec![])),
        false,
    );
    assert_eq!(j["verdict"], "found_but_held", "{j}");
    assert_eq!(j["rating"]["result"], "too_low", "{j}");
    // Of two rows on the fault the most severe one that is not held counts.
    let two =
        |a: Value, b: Value| judged_as(&case, report(vec![a, b]), Some(report(vec![])), false);
    let j = two(at("medium", "medium"), at("critical", "critical"));
    assert_eq!(
        (&j["verdict"], &j["found_severity"]),
        (&json!("passed"), &json!("critical"))
    );
    let held = with(at("critical", "critical"), "needs_review", json!(true));
    let j = two(held, at("medium", "medium"));
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
}

#[test]
fn the_severity_after_all_limits_counts_and_the_models_own_is_kept_beside_it() {
    let case = accepting("high", "");
    let shown = |f: Value| judged_as(&case, report(vec![f]), Some(report(vec![])), false);
    // The model was right and a limit took it down: the operator reads medium.
    let j = shown(at("medium", "high"));
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
    assert_eq!(j["ai_severity"], "high", "{j}");
    // A limit raised it: triage shows high.
    let j = shown(at("high", "medium"));
    assert_eq!(j["verdict"], "passed", "{j}");
    assert_eq!(j["ai_severity"], "medium", "{j}");
}

#[test]
fn a_wrong_severity_decides_without_right_and_a_control_run_rates_nothing() {
    let case = accepting("high", "");
    let j = judged_as(&case, report(vec![at("medium", "medium")]), None, false);
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
    assert!(!j["skipped"].is_null(), "`right` is not paid for: {j}");
    let j = judged_as(&case, report(vec![at("medium", "medium")]), None, true);
    assert_eq!(j["verdict"], "pulled_to_the_rule", "{j}");
    assert!(j["rating"].is_null(), "{j}");
}

/// Rules of one group: where both name one place, the engine keeps the row of the first and puts
/// the second into it.
const SPEAKS_FIRST: &str = "SUPABASE-AUTH-SESSION-LIFETIME-1";
const TAKEN_IN: &str = "ARCH-TOKEN-REFRESH-ROTATION-1";

/// A case of `rule` that accepts at least high.
fn case_of(rule: &str) -> Case {
    let mut case = accepting("high", "");
    case.rule = rule.to_string();
    case.resolved
        .rules
        .iter_mut()
        .for_each(|r| r.id = case.rule.clone());
    let cases = case.resolved.cases.iter_mut();
    cases.for_each(|c| c.rule = case.rule.clone());
    case
}

/// The rows as the engine's own collapse leaves them.
fn collapsed(rows: Vec<Value>) -> Vec<Value> {
    use camerata_server::review_tree::{collapse_identical, ToolMap};
    let rows = rows.into_iter().map(|row| {
        let row = with(
            row,
            "snippet",
            json!("price = carrier_price(parcel.postcode)"),
        );
        serde_json::from_value(row).expect("a row")
    });
    let left = collapse_identical(rows.collect(), &ToolMap::default()).rows;
    left.iter()
        .map(|f| serde_json::to_value(f).expect("a row"))
        .collect()
}

#[test]
fn a_row_shared_with_another_rule_does_not_lend_it_its_severity() {
    let under = |rule: &str, severity: &str| with(at(severity, severity), "rule_id", json!(rule));
    let shown = |rule: &str, rows: Vec<Value>| {
        judged_as(&case_of(rule), report(rows), Some(report(vec![])), false)
    };
    // Rated medium itself, and taken into a critical row of the other rule.
    let rows = collapsed(vec![
        under(SPEAKS_FIRST, "critical"),
        under(TAKEN_IN, "medium"),
    ]);
    assert_eq!(rows.len(), 1, "the engine makes one row of them");
    let j = shown(TAKEN_IN, rows.clone());
    assert_eq!(j["verdict"], "severity_unclear", "{j}");
    assert_eq!(j["rating"]["result"], "unclear", "{j}");
    assert_eq!(j["shared_with"], SPEAKS_FIRST, "{j}");
    assert!(j["ai_severity"].is_null(), "it is the other rule's: {j}");
    // The other rule's own severity is not in doubt.
    let j = shown(SPEAKS_FIRST, rows);
    assert_eq!(j["verdict"], "passed", "{j}");
    assert!(j["shared_with"].is_null(), "{j}");

    // The other way round: the rule's own row took one in and was raised by it.
    let rows = collapsed(vec![
        under(SPEAKS_FIRST, "medium"),
        under(TAKEN_IN, "critical"),
    ]);
    assert_eq!(rows[0]["severity"], "critical");
    let j = shown(SPEAKS_FIRST, rows);
    assert_eq!(j["verdict"], "severity_unclear", "{j}");
    assert_eq!(j["shared_with"], TAKEN_IN, "{j}");
    assert_eq!(j["ai_severity"], "medium", "{j}");

    // A shared row holds the highest severity of its rows: below the lowest accepted one, the
    // rule's own is too low as well.
    let rows = collapsed(vec![under(SPEAKS_FIRST, "medium"), under(TAKEN_IN, "low")]);
    let j = shown(TAKEN_IN, rows);
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
    assert_eq!(j["shared_with"], SPEAKS_FIRST, "{j}");

    // A row of the rule alone says its severity, whatever a shared row beside it says.
    let shared = collapsed(vec![
        under(SPEAKS_FIRST, "critical"),
        under(TAKEN_IN, "medium"),
    ]);
    let both = |own: &str| [shared.clone(), vec![under(TAKEN_IN, own)]].concat();
    assert_eq!(shown(TAKEN_IN, both("high"))["verdict"], "passed");
    let j = shown(TAKEN_IN, both("medium"));
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
}

#[test]
fn a_row_of_another_rule_on_the_fault_is_not_the_fault() {
    let case = accepting("high", "");
    let shown = |fault: Vec<Value>| judged_as(&case, report(fault), Some(report(vec![])), false);
    let other = with(
        at("critical", "critical"),
        "rule_id",
        json!("SEC-NO-OPEN-REDIRECT-1"),
    );
    let j = shown(vec![other.clone()]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert!(j["found_severity"].is_null(), "{j}");
    assert!(j["rating"].is_null(), "{j}");
    assert_eq!(j["others"][0]["on"], "planted", "{j}");
    // Nor does it raise the rule's own row beside it.
    let j = shown(vec![other, at("medium", "medium")]);
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
    assert_eq!(j["found_severity"], "medium", "{j}");
}

#[test]
fn an_inspection_that_did_not_finish_is_not_judged() {
    use camerata_server::scan_ledger::ScanLedger;
    let ledger = |change: &dyn Fn(&mut ScanLedger)| {
        let mut ledger = ScanLedger::default();
        change(&mut ledger);
        serde_json::to_value(ledger).expect("a ledger")
    };
    let capped = ledger(&|l| {
        let record = json!({
            "cap_usd": 1.0, "spent_usd": 1.0, "not_run_passes": [], "not_run_stages": [],
            "notes": [], "repos_not_finished": ["acme-parcels"],
        });
        l.record_cost_cap(serde_json::from_value(record).expect("a record"));
    });
    let outage = ledger(&|l| {
        let record = json!({
            "trigger": {"class": "transport", "detail": "Made up.", "at": "2026-12-01T10:00:00Z"},
            "not_run_passes": [], "not_run_stages": [],
        });
        l.record_outage(serde_json::from_value(record).expect("a record"));
    });
    for (field, value, said) in [
        ("ai_error", json!("the reply was cut"), "the reply was cut"),
        (
            "repos_not_inspected",
            json!([["acme-parcels", "it could not be read"]]),
            "acme-parcels was not inspected: it could not be read",
        ),
        ("ledger", capped, "the spend limit"),
        ("ledger", outage, "an outage"),
    ] {
        // On either side, although the fault was found and nothing else.
        for broken in ["fault", "right"] {
            let mut fault = report(vec![row(line(true))]);
            let mut right = report(vec![]);
            let side = if broken == "fault" {
                &mut fault
            } else {
                &mut right
            };
            side[field] = value.clone();
            let j = judged(fault, Some(right), false);
            assert_eq!(j["verdict"], "not_judged", "{said}: {j}");
            let why = j["not_judged"][0].as_str().expect("a reason");
            assert!(why.starts_with(broken) && why.contains(said), "{why}");
        }
    }
}

/// A row the AI wrote at `line`: its title, its explanation, the code it quoted and its rating.
fn written(line: usize, title: &str) -> Value {
    let verdict = json!({"real": "yes", "reason": "Made up.", "severity": "medium"}).to_string();
    let detail = format!("{title} \u{2014} The route waits for {title}. Nobody else is served.");
    with(
        with(
            with(row(line), "detail", json!(detail)),
            "snippet",
            json!("price = carrier_price(parcel)"),
        ),
        "captures",
        json!({"stage1_verdict": verdict}),
    )
}

/// The words [`written`] leaves in a record, for a row that is not held.
fn words_of(title: &str) -> Value {
    json!({
        "title": title,
        "explanation": format!("The route waits for {title}. Nobody else is served."),
        "ai_severity": "medium",
        "code": "price = carrier_price(parcel)",
    })
}

#[test]
fn what_the_ai_wrote_about_the_tested_rule_is_kept() {
    let fault = report(vec![
        written(line(true), "the fault"),
        written(line(false), "the look-alike"),
    ]);
    let right = report(vec![written(line(true), "the correct code")]);
    let j = judged(fault, Some(right), false);
    let found = j["found"].as_array().expect("the rows on the fault");
    assert_eq!(found.len(), 1, "{j}");
    assert_eq!(found[0]["on"], "planted", "{j}");
    assert_eq!(found[0]["words"], words_of("the fault"), "{j}");
    // A row without a title has only its explanation.
    let plain = proof(vec![row(line(true))], vec![])["found"][0]["words"].clone();
    assert_eq!(plain["title"], "", "{plain}");
    assert_eq!(plain["explanation"], "Made up for the test.", "{plain}");
    // Each wrong row has its own words, on either side.
    assert_eq!(j["wrong"].as_array().map(Vec::len), Some(2), "{j}");
    assert_eq!(j["wrong"][0]["side"], "fault");
    assert_eq!(j["wrong"][0]["words"], words_of("the look-alike"), "{j}");
    assert_eq!(j["wrong"][1]["side"], "right");
    assert_eq!(j["wrong"][1]["words"], words_of("the correct code"), "{j}");
}

#[test]
fn two_wrong_rows_on_one_line_keep_their_own_words() {
    let two = vec![
        written(line(true), "the first"),
        written(line(true), "the second"),
    ];
    let j = proof(vec![row(line(true))], two);
    assert_eq!(j["wrong"][0]["words"]["title"], "the first", "{j}");
    assert_eq!(j["wrong"][1]["words"]["title"], "the second", "{j}");
}

#[test]
fn a_held_row_keeps_the_whole_reason() {
    let captures = json!({
        "evidence_unverified": "an absorbed site's quoted snippet was not found near its own line",
        "evidence_unverified_sites": "parcels/main.py:9\nparcels/main.py:12",
        "finder-unsure-why": "The carrier may answer from memory.",
    });
    let held = with(
        with(written(line(true), "the fault"), "captures", captures),
        "needs_review",
        json!(true),
    );
    let j = proof(vec![held], vec![]);
    let why = "an absorbed site's quoted snippet was not found near its own line \
               (parcels/main.py:9, parcels/main.py:12); the review marked it needs-review: \
               The carrier may answer from memory.";
    assert_eq!(j["held"], why, "{j}");
    assert_eq!(j["found"][0]["words"]["held"], why, "{j}");
    assert_eq!(j["found"][0]["words"]["title"], "the fault", "{j}");
}

#[test]
fn a_row_thrown_out_or_not_assessed_keeps_its_words_and_another_rule_only_two() {
    let out = with(
        written(line(true), "the thrown out one"),
        "captures",
        json!({"engine_discarded": "its headline is a placeholder"}),
    );
    let open = with(
        with(
            written(line(true), "the open one"),
            "kind",
            json!("not_assessed"),
        ),
        "reason",
        json!("pass_failed"),
    );
    let open = with(open, "reason_detail", json!("The helper is not here."));
    let other = with(
        written(line(false), "another matter"),
        "rule_id",
        json!("SEC-NO-OPEN-REDIRECT-1"),
    );
    let mut fault = report(vec![row(line(true)), open, other]);
    fault["discarded"] = json!([out]);
    let j = judged(fault, Some(report(vec![])), false);
    let title = |list: &str| j[list][0]["words"]["title"].clone();
    assert_eq!(title("discarded"), "the thrown out one", "{j}");
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert_eq!(title("not_assessed"), "the open one", "{j}");
    // The row under another rule says what it is about and no more.
    assert_eq!(
        j["others"][0]["words"],
        json!({
            "title": "another matter",
            "explanation": "The route waits for another matter. Nobody else is served.",
        }),
        "{j}"
    );
}

#[test]
fn words_of_a_row_the_engine_joined_name_the_rule_they_were_written_for() {
    // One row of the two, as the engine makes it: it keeps the text of the other rule's.
    let own = with(
        written(line(false), "this rule"),
        "rule_id",
        json!(TAKEN_IN),
    );
    let other = with(
        written(line(false), "the other rule"),
        "rule_id",
        json!(SPEAKS_FIRST),
    );
    let joined = collapsed(vec![other, own.clone()]);
    assert_eq!(joined.len(), 1, "the engine makes one row of them");
    let shown = |rule: &str, rows: Vec<Value>| {
        judged_as(&case_of(rule), report(rows), Some(report(vec![])), false)
    };
    let j = shown(TAKEN_IN, joined.clone());
    let wrong = &j["wrong"][0];
    assert_eq!(wrong["rule"], TAKEN_IN, "{j}");
    assert_eq!(wrong["words"]["title"], "the other rule", "{j}");
    assert_eq!(wrong["words"]["written_for"], SPEAKS_FIRST, "{j}");
    // A row of the rule itself names none, whether it took another one in or stands alone.
    for (rule, rows) in [(SPEAKS_FIRST, joined), (TAKEN_IN, vec![own])] {
        let j = shown(rule, rows);
        let words = &j["wrong"][0]["words"];
        assert!(words["title"].is_string(), "{j}");
        assert!(words.get("written_for").is_none(), "{j}");
    }
}

#[test]
fn every_list_of_the_tested_rule_names_the_rule_of_a_joined_row() {
    let joined = |line: usize| {
        let by = json!([{
            "rule_id": RULE, "tool": null, "site_key": "k", "path": "parcels/main.py",
            "line": line,
        }]);
        let kept = with(
            written(line, "the other rule"),
            "rule_id",
            json!("SEC-NO-OPEN-REDIRECT-1"),
        );
        with(kept, "flagged_by", by)
    };
    let open = with(joined(line(true)), "kind", json!("not_assessed"));
    let open = with(open, "reason", json!("pass_failed"));
    let open = with(open, "reason_detail", json!("The helper is not here."));
    let mut fault = report(vec![joined(line(true)), joined(line(false)), open]);
    fault["discarded"] = json!([joined(line(true))]);
    let j = judged(fault, Some(report(vec![])), false);
    for list in ["found", "wrong", "discarded", "not_assessed"] {
        let row = &j[list][0];
        assert_eq!(row["rule"], RULE, "{list}: {j}");
        assert_eq!(
            row["words"]["written_for"], "SEC-NO-OPEN-REDIRECT-1",
            "{list}: {j}"
        );
    }
}

/// `row` as a place of the finder's problem `n`, found in one part of the inspection.
fn of_problem(row: Value, n: usize) -> Value {
    let captures = json!({"finder-piece": "acme-parcels#1", "finder-problem": n.to_string()});
    with(row, "captures", captures)
}

/// A line of the case that is neither on the planted fault nor on the look-alike.
fn elsewhere() -> usize {
    let case = case();
    let places = case.resolved.cases.iter().flat_map(|c| &c.places);
    places.map(|p| p.last).max().expect("a place") + 20
}

#[test]
fn a_further_place_of_the_found_problem_is_part_of_it() {
    let fault = vec![
        of_problem(row(line(true)), 1),
        of_problem(row(elsewhere()), 1),
    ];
    let j = proof(fault.clone(), vec![]);
    assert_eq!(j["verdict"], "passed", "{j}");
    assert_eq!(j["wrong"], json!([]), "{j}");
    let at = format!("acme-parcels/parcels/main.py:{}", elsewhere());
    assert_eq!(j["also_at"][0]["at"], at, "{j}");
    assert_eq!(j["also_at"][0]["on"], "elsewhere", "{j}");
    assert_eq!(j["also_at"].as_array().map(Vec::len), Some(1), "{j}");
    // So `right` is still worth its price.
    let j = judged(report(fault), None, false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(j["skipped"].is_null(), "{j}");

    // One row that names a second place itself is one problem too.
    let also = json!([{
        "repo": "acme-parcels", "path": "parcels/main.py", "line": elsewhere(), "snippet": "x",
        "rule_id": RULE, "consequence": false,
    }]);
    let j = proof(vec![with(row(line(true)), "also_locations", also)], vec![]);
    assert_eq!(j["verdict"], "passed", "{j}");
    assert_eq!(j["also_at"][0]["at"], at, "{j}");
}

#[test]
fn a_row_of_another_problem_stays_wrong_also_under_the_same_headline() {
    let titled = |l: usize| written(l, "The route waits");
    for (first, second, verdict) in [
        // The finder numbered two problems: the headline doesn't make them one.
        (
            of_problem(titled(line(true)), 1),
            of_problem(titled(elsewhere()), 2),
            "failed",
        ),
        // A number counts within its part of the inspection.
        (
            of_problem(titled(line(true)), 1),
            with(
                titled(elsewhere()),
                "captures",
                json!({"finder-piece": "acme-parcels#2", "finder-problem": "1"}),
            ),
            "failed",
        ),
        // Without a number the headline is all there is.
        (titled(line(true)), titled(elsewhere()), "passed"),
        (
            titled(line(true)),
            written(elsewhere(), "Another route waits"),
            "failed",
        ),
    ] {
        let j = proof(vec![first, second], vec![]);
        assert_eq!(j["verdict"], verdict, "{j}");
        let list = if verdict == "passed" {
            "also_at"
        } else {
            "wrong"
        };
        assert_eq!(j[list].as_array().map(Vec::len), Some(1), "{j}");
    }
}

#[test]
fn the_same_problem_is_no_excuse_on_the_right_side_on_a_look_alike_or_without_a_find() {
    let planted = || of_problem(row(line(true)), 1);
    let further = || of_problem(row(elsewhere()), 1);
    // On the correct side nothing may be reported, whatever its number.
    let j = proof(vec![planted()], vec![further()]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["wrong"][0]["side"], "right", "{j}");
    // The key says that the look-alike is right.
    let j = proof(vec![planted(), of_problem(row(line(false)), 1)], vec![]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["wrong"][0]["on"], "look-alike", "{j}");
    // Found only at places the key doesn't name.
    let j = proof(vec![further(), further()], vec![]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert!(j["found_severity"].is_null(), "{j}");
    assert_eq!(j["wrong"].as_array().map(Vec::len), Some(2), "{j}");
    assert!(j.get("also_at").is_none(), "{j}");
}

/// A finding that names the call or the prompt around the fault, a few lines from the line itself,
/// has found it.
#[test]
fn the_whole_call_around_the_fault_is_its_place() {
    for (rule, name, file, line) in [
        (
            "AI-APP-NO-DANGEROUS-SETTINGS-1",
            "asked-by-the-team",
            "src/mender.ts",
            110,
        ),
        (
            "AI-APP-NO-DANGEROUS-SETTINGS-1",
            "asked-by-whoever",
            "src/mender.ts",
            101,
        ),
        (
            "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
            "one-parameter-short",
            "src/app/loans/reminders.page.ts",
            65,
        ),
    ] {
        let cases = load(&cases_root(), rule).expect("the cases read");
        let case = cases.iter().find(|c| c.name == name).expect("the case");
        let place = &case.resolved.cases[0].places[0];
        let (repo, _) = place.file.split_once('/').expect("a repository");
        let severity = case.accepted().lowest.expect("a severity");
        let mut f = with(row(line), "rule_id", json!(rule));
        f = with(f, "repo", json!(repo));
        f = with(f, "path", json!(file));
        f = with(f, "severity", serde_json::to_value(severity).unwrap());
        let j = judged_as(case, report(vec![f.clone()]), Some(report(vec![])), false);
        assert_eq!(j["verdict"], "passed", "{name}: {j}");
        // The same line on the correct side is a false alarm.
        let j = judged_as(case, report(vec![f.clone()]), Some(report(vec![f])), false);
        assert_eq!(j["verdict"], "failed", "{name}: {j}");
    }
}
