//! Reading the output files and turning problems into findings (design section 2).

use std::collections::{BTreeMap, HashSet};

use super::checklist::AnswerKind;
use super::reply::{
    citation_map, parse_leads_answers, parse_outputs, scan_reply, to_findings, LeadOutcome,
    Problem, FINDER_BUSINESS_CAPTURE, FINDER_EFFORT_CAPTURE, FINDER_END_LINE_CAPTURE,
    FINDER_FIX_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_RULES_CAPTURE,
    FINDER_SURE_CAPTURE, FINDER_SURE_TWIN_CAPTURE, FINDER_UNSURE_WHY_CAPTURE, FINDER_WHY_CAPTURE,
};

fn entry(n: u32, path: &str) -> serde_json::Value {
    serde_json::json!({
        "n": n, "path": path, "line": 12, "end_line": 14, "severity": "high",
        "title": "Handler skips the authorization check",
        "code": "db.delete(id)", "what": "The route deletes without checking the caller.",
        "why": "Any caller can delete any record.", "fix": "Check the caller owns the record.",
        "sure": "yes", "effort": "low", "label": "missing authorization"
    })
}

fn outputs(files: &[(&str, String)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(k, v)| (format!("_camerata/out/{k}"), v.clone()))
        .collect()
}

fn piece_files() -> Vec<String> {
    vec!["src/a.rs".to_string(), "src/b.rs".to_string()]
}

pub(super) fn problem_for(n: u32, label: &str) -> Problem {
    Problem {
        n,
        path: "src/a.rs".into(),
        line: 12,
        end_line: Some(14),
        severity: "high".into(),
        title: "Handler skips the authorization check".into(),
        code: "db.delete(id)".into(),
        what: "The route deletes without checking the caller.".into(),
        why: "Any caller can delete any record.".into(),
        fix: "Check the caller owns the record.".into(),
        sure: true,
        effort: "low".into(),
        label: label.into(),
        business: String::new(),
        unsure_why: String::new(),
        only_another_way: false,
        named_by: Vec::new(),
        places: Vec::new(),
    }
}

#[test]
fn a_valid_problems_file_parses_every_field() {
    let json = serde_json::json!([entry(1, "src/a.rs"), entry(2, "src/b.rs")]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems.len(), 2);
    let p = &out.problems[0];
    assert_eq!((p.n, p.line, p.end_line), (1, 12, Some(14)));
    assert_eq!(p.severity, "high");
    assert!(p.sure);
    assert_eq!(p.effort, "low");
    assert_eq!(p.label, "missing authorization");
}

#[test]
fn problem_files_are_read_in_order_and_unsure_is_kept() {
    let mut second = entry(41, "src/b.rs");
    second["sure"] = serde_json::json!("unsure");
    let out = parse_outputs(
        &outputs(&[
            ("problems-2.json", serde_json::json!([second]).to_string()),
            (
                "problems-1.json",
                serde_json::json!([entry(1, "src/a.rs")]).to_string(),
            ),
        ]),
        &piece_files(),
    );
    let ns: Vec<u32> = out.problems.iter().map(|p| p.n).collect();
    assert_eq!(ns, vec![1, 41]);
    assert!(!out.problems[1].sure);
}

#[test]
fn a_malformed_file_is_reported_as_unusable_with_the_reason() {
    let mut missing_title = entry(3, "src/a.rs");
    missing_title.as_object_mut().map(|o| o.remove("title"));
    let mut bad_severity = entry(4, "src/a.rs");
    bad_severity["severity"] = serde_json::json!("catastrophic");
    let out = parse_outputs(
        &outputs(&[
            ("problems-1.json", "{not json".to_string()),
            (
                "problems-2.json",
                serde_json::json!([missing_title]).to_string(),
            ),
            (
                "problems-3.json",
                serde_json::json!([bad_severity]).to_string(),
            ),
            ("problems-4.json", serde_json::json!({"n": 1}).to_string()),
        ]),
        &piece_files(),
    );
    assert!(out.problems.is_empty());
    assert_eq!(out.unusable.len(), 4);
    let reasons: Vec<&str> = out.unusable.iter().map(|u| u.reason.as_str()).collect();
    assert!(reasons[0].contains("not valid JSON"), "{reasons:?}");
    assert!(reasons[1].contains("title"), "{reasons:?}");
    assert!(reasons[2].contains("severity"), "{reasons:?}");
    assert!(reasons[3].contains("array"), "{reasons:?}");
    assert!(out.unusable[0].file.ends_with("problems-1.json"));
}

#[test]
fn a_repeated_number_makes_the_file_unusable() {
    let out = parse_outputs(
        &outputs(&[
            (
                "problems-1.json",
                serde_json::json!([entry(1, "src/a.rs")]).to_string(),
            ),
            (
                "problems-2.json",
                serde_json::json!([entry(1, "src/b.rs")]).to_string(),
            ),
        ]),
        &piece_files(),
    );
    assert_eq!(out.problems.len(), 1, "the repeat is refused");
    assert!(
        out.unusable[0].reason.contains("number"),
        "{:?}",
        out.unusable
    );
}

#[test]
fn a_problem_whose_path_is_a_context_file_is_rejected_into_leads() {
    let json =
        serde_json::json!([entry(1, "src/a.rs"), entry(2, "src/context_only.rs")]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert_eq!(out.problems.len(), 1);
    assert_eq!(out.problems[0].path, "src/a.rs");
    assert_eq!(out.leads.len(), 1);
    assert_eq!(out.leads[0].path, "src/context_only.rs");
    assert_eq!(out.leads[0].line, 12);
    assert!(
        out.leads[0].what.contains("authorization"),
        "{:?}",
        out.leads[0]
    );
}

#[test]
fn leads_checklist_card_and_unread_are_parsed() {
    let leads =
        serde_json::json!([{"path": "lib/x.rs", "line": 5, "what": "unchecked input"}]).to_string();
    let checklist = serde_json::json!({
        "citations": [{"n": 1, "rule": "arch-alpha-1"}],
        "answers": [
            {"rule": "ARCH-ALPHA-1", "answer": "problems", "problems": [1]},
            {"rule": "RUST-ZED-1", "answer": "clean", "places": [{"path": "src/a.rs", "line": 3}, "src/b.rs:9", "src/b.rs"]},
            {"rule": "R-3", "answer": "not_applicable"},
            {"rule": "R-4", "answer": "clean", "places": ["src/a.rs:1"],
             "options": [{"id": "repo", "count": 3, "places": ["src/a.rs:1", "src/a.rs:2"]}, {"id": "direct", "count": 1}]}
        ]
    })
    .to_string();
    let out = parse_outputs(
        &outputs(&[
            ("leads.json", leads),
            ("checklist.json", checklist),
            ("card.md", "Entry points: main.\n".to_string()),
            ("unread.json", serde_json::json!(["src/b.rs"]).to_string()),
        ]),
        &piece_files(),
    );
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.leads[0].path, "lib/x.rs");
    assert_eq!(out.card.as_deref(), Some("Entry points: main.\n"));
    assert_eq!(out.unread, Some(vec!["src/b.rs".to_string()]));
    let file = out.checklist.expect("checklist parsed");
    assert_eq!(file.citations[0].problem, 1);
    assert_eq!(
        file.citations[0].rule, "ARCH-ALPHA-1",
        "rule ids are upper-cased"
    );
    assert_eq!(file.answers.len(), 4);
    assert_eq!(file.answers[0].kind, AnswerKind::Problems);
    assert_eq!(file.answers[1].kind, AnswerKind::Clean);
    assert_eq!(file.answers[1].places.len(), 3);
    assert_eq!(file.answers[1].places[1].path, "src/b.rs");
    assert_eq!(file.answers[1].places[1].line, Some(9));
    assert_eq!(file.answers[1].places[2].line, None);
    assert_eq!(file.answers[2].kind, AnswerKind::NotApplicable);
    assert_eq!(file.answers[3].options[0].count, 3);
    assert_eq!(file.answers[3].options[0].places.len(), 2);
}

#[test]
fn a_bad_checklist_answer_makes_checklist_json_unusable() {
    let bad = serde_json::json!({"answers": [{"rule": "R-1", "answer": "maybe"}]}).to_string();
    let out = parse_outputs(&outputs(&[("checklist.json", bad)]), &piece_files());
    assert!(out.checklist.is_none());
    assert!(
        out.unusable[0].reason.contains("answer"),
        "{:?}",
        out.unusable
    );
    let out = parse_outputs(
        &outputs(&[("unread.json", "{\"x\": 1}".to_string())]),
        &piece_files(),
    );
    assert!(out.unread.is_none());
    assert_eq!(out.unusable.len(), 1);
}

#[test]
fn a_cited_problem_carries_the_corpus_rule_id() {
    let adopted: HashSet<String> = ["ARCH-STRICT-LAYERING-1".to_string()].into();
    let citations: BTreeMap<u32, Vec<String>> =
        [(1, vec!["ARCH-STRICT-LAYERING-1".to_string()])].into();
    let (findings, _) = to_findings(
        "acme/app",
        "acme/app#1:abcd1234",
        &[problem_for(1, "layering")],
        &citations,
        &adopted,
    );
    assert_eq!(findings.len(), 1);
    let f = &findings[0];
    assert_eq!(f.rule_id, "ARCH-STRICT-LAYERING-1");
    assert_eq!(f.repo, "acme/app");
    assert_eq!(f.path, "src/a.rs");
    assert_eq!(f.line, 12);
    assert_eq!(f.severity, "high");
    assert_eq!(f.snippet, "db.delete(id)");
    assert!(f.detail.contains("Handler skips the authorization check"));
    assert!(f
        .detail
        .contains("The route deletes without checking the caller."));
    assert!(f.detail.contains("Any caller can delete any record."));
}

#[test]
fn an_uncited_problem_gets_an_ai_id_from_its_label() {
    let adopted: HashSet<String> = ["ARCH-STRICT-LAYERING-1".to_string()].into();
    let (findings, _) = to_findings(
        "acme/app",
        "k",
        &[problem_for(1, "missing authorization")],
        &BTreeMap::new(),
        &adopted,
    );
    assert_eq!(findings[0].rule_id, "AI-MISSING-AUTHORIZATION");
}

#[test]
fn fix_end_line_piece_key_sure_and_effort_ride_as_captures() {
    let (findings, _) = to_findings(
        "acme/app",
        "acme/app#2:ffff0000",
        &[problem_for(7, "x y")],
        &BTreeMap::new(),
        &HashSet::new(),
    );
    let c = &findings[0].captures;
    assert_eq!(
        c.get("finder-fix").map(String::as_str),
        Some("Check the caller owns the record.")
    );
    assert_eq!(c.get("finder-end-line").map(String::as_str), Some("14"));
    assert_eq!(
        c.get("finder-piece").map(String::as_str),
        Some("acme/app#2:ffff0000")
    );
    assert_eq!(c.get("finder-sure").map(String::as_str), Some("yes"));
    assert_eq!(c.get("finder-effort").map(String::as_str), Some("low"));
    assert_eq!(c.get("finder-problem").map(String::as_str), Some("7"));
}

#[test]
fn an_em_dash_in_model_prose_does_not_survive() {
    let mut p = problem_for(1, "label");
    p.title = "Missing check \u{2014} on delete".into();
    p.what = "The route skips it \u{2014} always.".into();
    p.fix = "Add it \u{2014} then test.".into();
    let (findings, _) = to_findings("acme/app", "k", &[p], &BTreeMap::new(), &HashSet::new());
    let f = &findings[0];
    // The one em dash the engine writes itself is the separator between the headline and the
    // detail; the dashes the model wrote must be gone from both sides of it and from the fix.
    let (headline, rest) = f
        .detail
        .split_once(" \u{2014} ")
        .expect("headline separator");
    let all = format!("{headline} {rest} {} {:?}", f.snippet, f.captures);
    assert!(
        !all.contains('\u{2014}') && !all.contains('\u{2013}'),
        "{all}"
    );
    assert!(headline.contains("Missing check"), "{headline}");
}

#[test]
fn the_scan_reply_names_the_cited_rule_or_the_label() {
    let citations: BTreeMap<u32, Vec<String>> = [(1, vec!["RUST-ZED-1".to_string()])].into();
    let reply = scan_reply(
        &[problem_for(1, "ignored label"), problem_for(2, "own label")],
        &citations,
    );
    let v: serde_json::Value = serde_json::from_str(&reply).expect("valid json");
    let list = v["findings"].as_array().expect("findings array");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["rule"], "RUST-ZED-1");
    assert_eq!(list[1]["rule"], "own label");
    assert_eq!(list[0]["path"], "src/a.rs");
    assert_eq!(list[0]["line"], 12);
    assert_eq!(list[0]["code"], "db.delete(id)");
}

#[test]
fn a_secret_in_the_models_quote_is_redacted_by_the_parser() {
    let secret = "sk_live_4eC39HqLyjWDarjtT1zdp7dcAbCdEfGhIjKl";
    let mut p = problem_for(1, "hardcoded key");
    p.code = format!("const KEY = \"{secret}\";");
    let (findings, _) = to_findings("acme/app", "k", &[p], &BTreeMap::new(), &HashSet::new());
    assert!(!serde_json::to_string(&findings[0])
        .expect("serializes")
        .contains(secret));
}

const ALL_FINDER_KEYS: [&str; 15] = [
    FINDER_UNSURE_WHY_CAPTURE,
    FINDER_BUSINESS_CAPTURE,
    FINDER_WHY_CAPTURE,
    FINDER_PIECE_CAPTURE,
    FINDER_SURE_CAPTURE,
    FINDER_SURE_TWIN_CAPTURE,
    FINDER_EFFORT_CAPTURE,
    FINDER_FIX_CAPTURE,
    FINDER_PROBLEM_CAPTURE,
    super::reply::FINDER_PLACE_CAPTURE,
    FINDER_END_LINE_CAPTURE,
    super::reply::FINDER_START_LINE_CAPTURE,
    FINDER_RULES_CAPTURE,
    super::reply::FINDER_NAMED_FAULT_CAPTURE,
    super::reply::FINDER_RULE_BY_ITSELF_CAPTURE,
];

#[test]
fn every_finder_capture_key_is_named_once_and_listed_as_bookkeeping() {
    let names = [
        "finder-unsure-why",
        "finder-business",
        "finder-why",
        "finder-piece",
        "finder-sure",
        "finder-sure-twin",
        "finder-effort",
        "finder-fix",
        "finder-problem",
        "finder-place",
        "finder-end-line",
        "finder-start-line",
        "finder-rules",
        "finder-named-fault",
        "finder-rule-by-itself",
    ];
    assert_eq!(ALL_FINDER_KEYS, names);
    for key in ALL_FINDER_KEYS {
        assert!(
            crate::ai_audit::BOOKKEEPING_CAPTURE_KEYS.contains(&key),
            "{key} is not a bookkeeping key"
        );
    }
}

#[test]
fn two_unrelated_problems_from_one_piece_are_not_one_cause() {
    let mut a = problem_for(1, "missing authorization");
    a.path = "src/a.rs".into();
    let mut b = problem_for(2, "weak hashing");
    b.path = "src/b.rs".into();
    b.title = "Passwords are hashed with MD5".into();
    b.what = "The hash is fast and unsalted.".into();
    b.why = "Stolen hashes fall quickly.".into();
    b.code = "md5(password)".into();
    b.fix = "Use a slow salted hash.".into();
    let (findings, _) = to_findings(
        "acme/app",
        "acme/app#1:abcd1234",
        &[a, b],
        &BTreeMap::new(),
        &HashSet::new(),
    );
    assert_eq!(findings.len(), 2);
    // Both carry the same piece, sureness and effort: that is bookkeeping, not an object.
    assert_eq!(
        findings[0].captures.get(FINDER_PIECE_CAPTURE),
        findings[1].captures.get(FINDER_PIECE_CAPTURE)
    );
    assert!(
        !crate::ai_audit::finding_merge::shared_captured_object(&findings[0], &findings[1]),
        "the finder captures linked two problems"
    );
    assert!(
        crate::ai_audit::finding_merge::same_cause_signal(&findings[0], &findings[1], None)
            .is_none(),
        "two unrelated agent problems were read as one cause"
    );
}

#[test]
fn a_problems_json_file_is_unusable_never_ignored_and_counted_files_are_exact() {
    let one = serde_json::json!([entry(1, "src/a.rs")]).to_string();
    // A stray name that does NOT parse as a problems list is never ignored.
    let out = parse_outputs(
        &outputs(&[("problems.json", "{\"note\": 1}".to_string())]),
        &piece_files(),
    );
    assert!(out.problems.is_empty());
    assert_eq!(out.unusable.len(), 1, "{:?}", out.unusable);
    assert!(out.unusable[0].file.ends_with("problems.json"));
    assert_eq!(
        out.problems_files, 0,
        "problems.json is not a problems file"
    );
    // An intended change (round 2): a stray name that parses as a problems list is read as one.
    let out = parse_outputs(&outputs(&[("problems.json", one.clone())]), &piece_files());
    assert_eq!(out.problems.len(), 1);
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems_files, 1);

    // A file nobody reads, in a folder or at the top, is visible too.
    let out = parse_outputs(
        &outputs(&[
            ("notes.txt", "x".to_string()),
            ("sub/problems-1.json", one.clone()),
            ("card.md", "c".to_string()),
        ]),
        &piece_files(),
    );
    assert_eq!(out.unusable.len(), 2, "{:?}", out.unusable);
    assert!(out.card.is_some());
    assert_eq!(out.problems_files, 0);

    // No output at all: zero problems files, so the runner can fail the piece.
    let none = parse_outputs(&BTreeMap::new(), &piece_files());
    assert_eq!(none.problems_files, 0);
    assert!(none.unusable.is_empty());

    // Two problems files, one of them unusable: both were seen.
    let two = parse_outputs(
        &outputs(&[
            ("problems-1.json", one),
            ("problems-2.json", "{not json".to_string()),
        ]),
        &piece_files(),
    );
    assert_eq!(two.problems_files, 2);
    assert_eq!(two.unusable.len(), 1);
}

#[test]
fn leads_are_numbered_keep_their_source_problem_and_are_cleaned() {
    let secret = "sk_live_4eC39HqLyjWDarjtT1zdp7dcAbCdEfGhIjKl";
    let mut moved = entry(2, "src/context_only.rs");
    moved["what"] = serde_json::json!("It skips the check \u{2014} always.");
    let problems = serde_json::json!([entry(1, "src/a.rs"), moved]).to_string();
    let leads = serde_json::json!([
        {"path": "lib/x.rs", "line": 5, "what": format!("Key {secret} \u{2013} in the open")},
        {"path": "lib/y.rs", "what": "no line given"}
    ])
    .to_string();
    let out = parse_outputs(
        &outputs(&[("problems-1.json", problems), ("leads.json", leads)]),
        &piece_files(),
    );
    assert_eq!(out.leads.len(), 3);
    assert_eq!(
        out.leads.iter().map(|l| l.n).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(out.leads[0].source_problem, Some(2));
    assert_eq!(out.leads[1].source_problem, None);
    for lead in &out.leads {
        assert!(
            !lead.what.contains('\u{2014}') && !lead.what.contains('\u{2013}'),
            "{lead:?}"
        );
        assert!(!lead.what.contains(secret), "{lead:?}");
    }
    assert!(out.leads[1].what.contains("Key"), "{:?}", out.leads[1]);
}

fn free_text_adopted() -> HashSet<String> {
    [
        "JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1".to_string(),
        "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        "ARCH-STRICT-LAYERING-1".to_string(),
    ]
    .into()
}

#[test]
fn a_free_text_label_is_never_matched_to_a_rule_however_close() {
    let adopted = free_text_adopted();
    for label in [
        // A typo of an adopted id.
        "JAVASCRIPT-TYPESRIPT-NO-NON-NULL-ASSERTION-1",
        // An adopted id without its version suffix.
        "SEC-NO-RAW-SQL-CONCAT",
        // Words that spell an adopted id.
        "sec no raw sql concat 1",
    ] {
        let (findings, _) = to_findings(
            "acme/app",
            "k",
            &[problem_for(1, label)],
            &BTreeMap::new(),
            &adopted,
        );
        assert!(
            findings[0].rule_id.starts_with("AI-"),
            "label {label:?} cited {}",
            findings[0].rule_id
        );
        assert!(!adopted.contains(&findings[0].rule_id), "{label:?}");
    }
}

#[test]
fn only_an_exact_rule_id_as_the_label_cites_a_rule() {
    let adopted = free_text_adopted();
    for label in ["ARCH-STRICT-LAYERING-1", "arch-strict-layering-1"] {
        let (findings, _) = to_findings(
            "acme/app",
            "k",
            &[problem_for(1, label)],
            &BTreeMap::new(),
            &adopted,
        );
        assert_eq!(findings[0].rule_id, "ARCH-STRICT-LAYERING-1", "{label:?}");
    }
}

#[test]
fn every_rule_a_problem_cites_is_recorded_not_only_the_first() {
    let adopted: HashSet<String> = [
        "ARCH-STRICT-LAYERING-1".to_string(),
        "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
    ]
    .into();
    let cites = vec![
        super::checklist::Citation {
            problem: 1,
            rule: "ARCH-STRICT-LAYERING-1".into(),
            severity: None,
            named_fault: false,
        },
        super::checklist::Citation {
            problem: 1,
            rule: "SEC-NO-RAW-SQL-CONCAT-1".into(),
            severity: None,
            named_fault: false,
        },
        super::checklist::Citation {
            problem: 1,
            rule: "arch-strict-layering-1".into(),
            severity: None,
            named_fault: false,
        },
    ];
    let map = citation_map(&super::checklist::Checklist::default(), &cites, &[]);
    assert_eq!(
        map[&1],
        vec![
            "ARCH-STRICT-LAYERING-1".to_string(),
            "SEC-NO-RAW-SQL-CONCAT-1".to_string()
        ],
        "in the order cited, none twice"
    );
    let (findings, _) = to_findings("acme/app", "k", &[problem_for(1, "x y")], &map, &adopted);
    let f = &findings[0];
    assert_eq!(f.rule_id, "ARCH-STRICT-LAYERING-1");
    assert_eq!(f.also_matches, vec!["SEC-NO-RAW-SQL-CONCAT-1".to_string()]);
    assert_eq!(
        f.captures.get(FINDER_RULES_CAPTURE).map(String::as_str),
        Some("ARCH-STRICT-LAYERING-1,SEC-NO-RAW-SQL-CONCAT-1")
    );
}

fn lead(n: u32, path: &str) -> super::reply::Lead {
    super::reply::Lead {
        n,
        path: path.into(),
        line: 5,
        what: "w".into(),
        source_problem: None,
        severity: None,
    }
}

#[test]
fn every_lead_must_be_answered_and_an_unanswered_one_is_reported() {
    let leads = vec![
        lead(1, "lib/x.rs"),
        lead(2, "lib/y.rs"),
        lead(3, "lib/z.rs"),
    ];
    let problems = vec![(10, "lib/x.rs".to_string()), (11, "lib/y.rs".to_string())];
    let text = serde_json::json!([
        {"lead": 1, "covered_by": 10},
        {"lead": 2, "new_problem": 11}
    ])
    .to_string();
    let a = parse_leads_answers(Some(&text), &leads, &problems);
    assert_eq!(a.answered.len(), 2);
    assert_eq!(a.answered[0].outcome, LeadOutcome::CoveredBy(10));
    assert_eq!(a.answered[1].outcome, LeadOutcome::NewProblem(11));
    assert_eq!(a.unanswered, vec![3]);
    assert_eq!(a.unresolved(), vec![3]);
    assert!(a.unusable.is_none());

    // No file at all: every lead is unanswered.
    let none = parse_leads_answers(None, &leads, &problems);
    assert_eq!(none.unanswered, vec![1, 2, 3]);
    // Not JSON: every lead is unanswered and the reason is kept.
    let bad = parse_leads_answers(Some("{nope"), &leads, &problems);
    assert_eq!(bad.unanswered, vec![1, 2, 3]);
    assert!(bad.unusable.is_some());
}

#[test]
fn a_covered_by_answer_must_name_a_problem_at_the_leads_file() {
    let leads = vec![
        lead(1, "lib/x.rs"),
        lead(2, "lib/y.rs"),
        lead(3, "lib/z.rs"),
    ];
    let problems = vec![(10, "lib/other.rs".to_string())];
    let text = serde_json::json!({"answers": [
        {"lead": 1, "covered_by": 10},
        {"lead": 2, "covered_by": 99},
        {"lead": 3},
        {"lead": 7, "covered_by": 10}
    ]})
    .to_string();
    let a = parse_leads_answers(Some(&text), &leads, &problems);
    assert!(a.answered.is_empty());
    assert_eq!(a.invalid.len(), 3, "{:?}", a.invalid);
    assert_eq!(a.unknown_leads, vec![7]);
    assert_eq!(a.unresolved(), vec![1, 2, 3]);
}

fn bounded_rule(id: &str, min: Option<&str>, max: Option<&str>) -> super::checklist::ChecklistRule {
    super::checklist::ChecklistRule {
        id: id.to_string(),
        title: id.to_string(),
        directive: "d".to_string(),
        min_severity: min.map(str::to_string),
        max_severity: max.map(str::to_string),
        policy: false,
        note_only: false,
        options: Vec::new(),
        applies_when: None,
        stacks: Vec::new(),
    }
}

fn cite(problem: u32, rule: &str) -> super::checklist::Citation {
    super::checklist::Citation {
        problem,
        rule: rule.to_string(),
        severity: None,
        named_fault: false,
    }
}

/// A citation with the severity the agent gives the problem once it has read the rule.
fn rated(problem: u32, rule: &str, severity: &str) -> super::checklist::Citation {
    super::checklist::Citation {
        severity: Some(severity.to_string()),
        named_fault: false,
        ..cite(problem, rule)
    }
}

#[test]
fn a_citations_severity_replaces_the_first_rating_up_and_down() {
    let mut problems: Vec<Problem> = (1..=5).map(|n| problem_for(n, "x y")).collect();
    for p in &mut problems {
        p.severity = "medium".to_string();
    }
    let changed = super::reply::rate_by_citation(
        &mut problems,
        &[
            rated(1, "ARCH-A-1", "high"),
            rated(2, "ARCH-A-1", "low"),
            // Two rules: the higher severity counts, in either order.
            rated(3, "ARCH-A-1", "low"),
            rated(3, "ARCH-B-1", "critical"),
            // No severity in the citation: the first rating stays, also beside a lower one.
            cite(4, "ARCH-A-1"),
            rated(5, "ARCH-A-1", "low"),
            cite(5, "ARCH-B-1"),
            rated(9, "ARCH-A-1", "critical"),
        ],
        &super::checklist::Checklist::default(),
    );
    let now: Vec<&str> = problems.iter().map(|p| p.severity.as_str()).collect();
    assert_eq!(now, ["high", "low", "critical", "medium", "medium"]);
    assert_eq!(
        changed,
        [
            "problem 1 from medium to high (ARCH-A-1)",
            "problem 2 from medium to low (ARCH-A-1)",
            "problem 3 from medium to critical (ARCH-B-1)",
        ]
    );
}

/// A rule that only notes which way the app does it rates habits. Its citation says nothing about
/// the harm, neither up nor down, and it is never the finding's rule while another one is cited.
#[test]
fn a_note_only_rule_rates_nothing_and_comes_last() {
    let list = super::checklist::Checklist {
        rules: vec![
            super::checklist::ChecklistRule {
                note_only: true,
                ..bounded_rule("ARCH-A-NOTE-1", None, None)
            },
            bounded_rule("ARCH-B-1", None, Some("low")),
        ],
        rule_index: false,
        place_texts: false,
    };
    let mut problems: Vec<Problem> = (1..=2).map(|n| problem_for(n, "x y")).collect();
    for p in &mut problems {
        p.severity = "high".to_string();
    }
    let citations = [
        rated(1, "ARCH-A-NOTE-1", "low"),
        rated(2, "ARCH-A-NOTE-1", "critical"),
        rated(2, "ARCH-B-1", "medium"),
    ];
    super::reply::rate_by_citation(&mut problems, &citations, &list);
    let now: Vec<&str> = problems.iter().map(|p| p.severity.as_str()).collect();
    assert_eq!(now, ["high", "medium"]);
    let map = super::reply::citation_map(&list, &citations, &problems);
    assert_eq!(map[&2], ["ARCH-B-1", "ARCH-A-NOTE-1"]);
}

#[test]
fn a_citation_without_a_usable_severity_leaves_the_first_rating() {
    let read = |citation: &str| {
        let text = format!("{{\"citations\": [{citation}], \"answers\": []}}");
        let files = [("_camerata/out/checklist.json".to_string(), text)].into();
        super::reply::parse_outputs(&files, &[])
    };
    let severity = |citation: &str| {
        read(citation).checklist.unwrap().citations[0]
            .severity
            .clone()
    };
    assert_eq!(severity(r#"{"n": 1, "rule": "A-1"}"#), None);
    assert_eq!(
        severity(r#"{"n": 1, "rule": "A-1", "severity": null}"#),
        None
    );
    assert_eq!(
        severity(r#"{"n": 1, "rule": "A-1", "severity": "high"}"#).as_deref(),
        Some("high")
    );
    let made_up = r#"{"n": 1, "rule": "A-1", "severity": "urgent"}"#;
    assert_eq!(severity(made_up), None);
    assert!(read(made_up).unusable.is_empty(), "the answers are kept");
}

#[test]
fn the_strictest_cited_rule_is_first_whatever_order_the_model_cited_in() {
    let checklist = super::checklist::Checklist {
        rules: vec![
            bounded_rule("A-CAPPED-1", None, Some("medium")),
            bounded_rule("B-FLOOR-1", Some("high"), None),
            bounded_rule("C-HIGHER-FLOOR-1", Some("critical"), None),
            bounded_rule("D-PLAIN-1", None, None),
        ],
        rule_index: false,
        place_texts: false,
    };
    let forward = citation_map(
        &checklist,
        &[cite(1, "A-CAPPED-1"), cite(1, "B-FLOOR-1")],
        &[],
    );
    let backward = citation_map(
        &checklist,
        &[cite(1, "B-FLOOR-1"), cite(1, "A-CAPPED-1")],
        &[],
    );
    assert_eq!(forward[&1][0], "B-FLOOR-1");
    assert_eq!(backward[&1][0], "B-FLOOR-1");
    assert_eq!(forward, backward);
    // The higher maximum (none is the highest), then the higher minimum, then the id.
    let all = citation_map(
        &checklist,
        &[
            cite(2, "A-CAPPED-1"),
            cite(2, "D-PLAIN-1"),
            cite(2, "B-FLOOR-1"),
            cite(2, "C-HIGHER-FLOOR-1"),
        ],
        &[],
    );
    assert_eq!(
        all[&2],
        vec!["C-HIGHER-FLOOR-1", "B-FLOOR-1", "D-PLAIN-1", "A-CAPPED-1"]
    );
}

/// The row gets the bounds of its first rule, so the rule that allows the most comes first: a
/// problem rated high is not capped by the smaller rule it was also cited to.
#[test]
fn of_two_cited_rules_with_a_maximum_the_higher_one_is_first() {
    let checklist = super::checklist::Checklist {
        rules: vec![
            bounded_rule("A-LOW-1", None, Some("low")),
            bounded_rule("B-NARROW-1", Some("high"), Some("high")),
            bounded_rule("C-WIDE-1", Some("medium"), Some("critical")),
            bounded_rule("D-HIGH-1", None, Some("high")),
        ],
        rule_index: false,
        place_texts: false,
    };
    let first = |a: &str, b: &str| {
        let one = citation_map(&checklist, &[cite(1, a), cite(1, b)], &[])[&1][0].clone();
        let other = citation_map(&checklist, &[cite(1, b), cite(1, a)], &[])[&1][0].clone();
        assert_eq!(one, other);
        one
    };
    assert_eq!(first("A-LOW-1", "D-HIGH-1"), "D-HIGH-1");
    assert_eq!(first("B-NARROW-1", "C-WIDE-1"), "C-WIDE-1");
    assert_eq!(first("B-NARROW-1", "D-HIGH-1"), "B-NARROW-1");
}

/// The problem is filed where it ends up most severe. A rule whose text says that its problems are
/// high (minimum and maximum) keeps one that was rated lower, also beside a rule without bounds, and
/// a critical problem still goes to the rule that allows critical.
#[test]
fn a_problem_is_filed_under_the_rule_that_makes_it_most_severe() {
    let checklist = super::checklist::Checklist {
        rules: vec![
            bounded_rule("A-ALWAYS-HIGH-1", Some("high"), Some("high")),
            bounded_rule("B-PLAIN-1", None, None),
            bounded_rule("C-WIDE-1", Some("medium"), Some("critical")),
        ],
        rule_index: false,
        place_texts: false,
    };
    for (severity, other, expect) in [
        ("low", "B-PLAIN-1", "A-ALWAYS-HIGH-1"),
        ("medium", "B-PLAIN-1", "A-ALWAYS-HIGH-1"),
        ("medium", "C-WIDE-1", "A-ALWAYS-HIGH-1"),
        ("critical", "B-PLAIN-1", "B-PLAIN-1"),
        ("critical", "C-WIDE-1", "C-WIDE-1"),
    ] {
        let mut problem = problem_for(1, "x y");
        problem.severity = severity.to_string();
        for order in [["A-ALWAYS-HIGH-1", other], [other, "A-ALWAYS-HIGH-1"]] {
            let cited = order.map(|r| cite(1, r));
            let map = citation_map(&checklist, &cited, std::slice::from_ref(&problem));
            assert_eq!(map[&1][0], expect, "{severity} beside {other}");
        }
    }
}

/// A rule that is only our own opinion never takes a place from another rule, whatever maximum or
/// minimum the two have (#1642).
#[test]
fn a_policy_rule_comes_after_every_other_cited_rule_whatever_the_bounds() {
    let bounds = [
        None,
        Some("low"),
        Some("medium"),
        Some("high"),
        Some("critical"),
    ];
    for (p_min, p_max) in bounds.iter().flat_map(|a| bounds.map(|b| (*a, b))) {
        for (o_min, o_max) in bounds.iter().flat_map(|a| bounds.map(|b| (*a, b))) {
            let mut opinion = bounded_rule("A-OPINION-1", p_min, p_max);
            opinion.policy = true;
            let checklist = super::checklist::Checklist {
                rules: vec![opinion, bounded_rule("B-SOURCED-1", o_min, o_max)],
                rule_index: false,
                place_texts: false,
            };
            for order in [
                ["A-OPINION-1", "B-SOURCED-1"],
                ["B-SOURCED-1", "A-OPINION-1"],
            ] {
                let map = citation_map(&checklist, &order.map(|r| cite(1, r)), &[]);
                assert_eq!(
                    map[&1],
                    vec!["B-SOURCED-1", "A-OPINION-1"],
                    "opinion {p_min:?} to {p_max:?}, other {o_min:?} to {o_max:?}"
                );
            }
        }
    }
}

#[test]
fn the_finding_takes_its_rule_from_the_strictest_citation() {
    let checklist = super::checklist::Checklist {
        rules: vec![
            bounded_rule("A-CAPPED-1", None, Some("medium")),
            bounded_rule("B-FLOOR-1", Some("high"), None),
        ],
        rule_index: false,
        place_texts: false,
    };
    let adopted: HashSet<String> = ["A-CAPPED-1".to_string(), "B-FLOOR-1".to_string()].into();
    let map = citation_map(
        &checklist,
        &[cite(1, "A-CAPPED-1"), cite(1, "B-FLOOR-1")],
        &[],
    );
    let (findings, _) = to_findings("acme/app", "k", &[problem_for(1, "x y")], &map, &adopted);
    assert_eq!(findings[0].rule_id, "B-FLOOR-1");
    assert_eq!(findings[0].also_matches, vec!["A-CAPPED-1".to_string()]);
}

/// #1772: two rules of equal strictness are cited for one problem. The one its title was written
/// for keys it, so the row's rule, its heading and its fix come from one fault. The ids are in an
/// order that would pick the other one.
#[test]
fn among_equally_strict_rules_the_one_the_title_names_is_first() {
    let titled = |id: &str, title: &str| super::checklist::ChecklistRule {
        title: title.to_string(),
        ..bounded_rule(id, Some("high"), None)
    };
    let audit = "SQL-PRIVILEGED-WRITE-AUDIT-1";
    let authz = "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1";
    let mut checklist = super::checklist::Checklist {
        rules: vec![
            titled(
                audit,
                "A privileged write (a role grant, a permission change) leaves an append-only \
                 audit-log entry, not just the mutated row",
            ),
            titled(
                authz,
                "A SECURITY DEFINER function that writes data must check caller \
                 identity/role/ownership before writing",
            ),
        ],
        rule_index: false,
        place_texts: false,
    };
    let adopted: HashSet<String> = [audit.to_string(), authz.to_string()].into();
    let mut problem = problem_for(1, "x y");
    problem.title = "The database function confirm_booking has no authorization check".to_string();
    let problems = [problem];
    let cited = [cite(1, audit), cite(1, authz)];
    let map = citation_map(&checklist, &cited, &problems);
    let (findings, _) = to_findings("acme/app", "k", &problems, &map, &adopted);
    assert_eq!(findings[0].rule_id, authz);
    assert_eq!(findings[0].also_matches, vec![audit.to_string()]);
    // A stricter rule still leads: the title never moves a severity bound.
    checklist.rules[0].min_severity = Some("critical".to_string());
    let map = citation_map(&checklist, &cited, &problems);
    assert_eq!(map[&1][0], audit);
}

/// A word or two in common decides nothing: without a clear margin the order is the ids', as it
/// was before titles were read. The rule the agent wrote as the label still leads.
#[test]
fn among_equally_strict_rules_one_shared_word_does_not_decide() {
    let titled = |id: &str, title: &str| super::checklist::ChecklistRule {
        title: title.to_string(),
        ..bounded_rule(id, Some("high"), None)
    };
    let (first, second) = ("ARCH-ALPHA-1", "ARCH-BETA-1");
    let checklist = super::checklist::Checklist {
        rules: vec![
            titled(first, "Writes are checked on the server"),
            titled(second, "A role change leaves a record"),
        ],
        rule_index: false,
        place_texts: false,
    };
    let mut problem = problem_for(1, "x y");
    problem.title = "Any signed-in user can take the admin role".to_string();
    let cited = [cite(1, second), cite(1, first)];
    let map = citation_map(&checklist, &cited, std::slice::from_ref(&problem));
    assert_eq!(map[&1], [first, second]);
    problem.label = second.to_string();
    let map = citation_map(&checklist, &cited, std::slice::from_ref(&problem));
    assert_eq!(map[&1], [second, first]);
}

#[test]
fn the_word_for_sure_is_read_tolerantly_and_anything_else_is_unusable() {
    for (word, expected) in [
        ("yes", true),
        ("true", true),
        ("High", true),
        ("sure", true),
        (" certain ", true),
        ("unsure", false),
        ("no", false),
        ("false", false),
        ("low", false),
        ("medium", false),
        ("unclear", false),
    ] {
        let mut e = entry(1, "src/a.rs");
        e["sure"] = serde_json::json!(word);
        let out = parse_outputs(
            &outputs(&[("problems-1.json", serde_json::json!([e]).to_string())]),
            &piece_files(),
        );
        assert!(out.unusable.is_empty(), "{word}: {:?}", out.unusable);
        assert_eq!(out.problems[0].sure, expected, "{word}");
    }
    let mut e = entry(1, "src/a.rs");
    e["sure"] = serde_json::json!("banana");
    let out = parse_outputs(
        &outputs(&[("problems-1.json", serde_json::json!([e]).to_string())]),
        &piece_files(),
    );
    assert_eq!(out.unusable.len(), 1);
    assert!(
        out.unusable[0].reason.contains("yes or unsure"),
        "{}",
        out.unusable[0].reason
    );
}

#[test]
fn places_parse_and_a_problem_without_them_has_none() {
    let mut with = entry(1, "src/a.rs");
    with["places"] = serde_json::json!([
        {"path": "src/b.rs", "line": 3},
        {"path": "./src/a.rs", "line": 20, "end_line": 22}
    ]);
    let json = serde_json::json!([with, entry(2, "src/b.rs")]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.unusable.is_empty() && out.notes.is_empty(), "{out:?}");
    assert_eq!(out.problems[0].places.len(), 2);
    assert_eq!(out.problems[0].places[1].path, "src/a.rs");
    assert_eq!(out.problems[0].places[1].end_line, Some(22));
    assert!(out.problems[1].places.is_empty());
}

#[test]
fn an_entry_with_no_path_is_dropped_with_a_note_and_an_out_of_piece_place_becomes_a_lead() {
    let mut p = entry(1, "src/a.rs");
    p["places"] = serde_json::json!([
        {"path": "src/b.rs", "line": 3},
        {"path": "src/elsewhere.rs", "line": 9},
        {"line": 5},
        7,
        ""
    ]);
    let json = serde_json::json!([p]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems.len(), 1);
    assert_eq!(out.problems[0].places.len(), 1);
    assert_eq!(out.notes.len(), 3, "{:?}", out.notes);
    // A place outside the part is a lead, exactly as a problem whose own path is outside is.
    assert_eq!(out.leads.len(), 1, "{:?}", out.leads);
    assert_eq!(
        (
            out.leads[0].path.as_str(),
            out.leads[0].line,
            out.leads[0].source_problem
        ),
        ("src/elsewhere.rs", 9, Some(1))
    );
    assert_eq!(out.leads[0].severity.as_deref(), Some("high"));
}

#[test]
fn a_place_written_as_text_path_and_line_parses() {
    let mut p = entry(1, "src/a.rs");
    p["places"] = serde_json::json!(["src/b.rs:12", "./src/b.rs:20-25"]);
    let json = serde_json::json!([p]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let places = &out.problems[0].places;
    assert_eq!(places.len(), 2, "{places:?}");
    assert_eq!(
        (places[0].path.as_str(), places[0].line, places[0].end_line),
        ("src/b.rs", 12, None)
    );
    assert_eq!(
        (places[1].path.as_str(), places[1].line, places[1].end_line),
        ("src/b.rs", 20, Some(25))
    );
}

#[test]
fn a_text_place_with_a_malformed_line_part_keeps_its_real_path() {
    let cases: [(&str, usize, Option<usize>); 6] = [
        ("src/b.rs:abc", 0, None),
        ("src/b.rs:12-", 12, None),
        ("src/b.rs:-5", 0, None),
        ("src/b.rs:12:5", 12, None),
        ("src/b.rs: 12", 12, None),
        ("src/b.rs:12-20", 12, Some(20)),
    ];
    for (text, line, end) in cases {
        let mut p = entry(1, "src/a.rs");
        p["places"] = serde_json::json!([text]);
        let json = serde_json::json!([p]).to_string();
        let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
        assert!(
            out.notes.is_empty() && out.leads.is_empty(),
            "{text}: {out:?}"
        );
        let places = &out.problems[0].places;
        assert_eq!(places.len(), 1, "{text}: {places:?}");
        assert_eq!(places[0].path, "src/b.rs", "{text}");
        assert_eq!((places[0].line, places[0].end_line), (line, end), "{text}");
    }
}

#[test]
fn a_windows_drive_path_in_a_text_place_keeps_its_drive() {
    let (path, line, end) = super::reply::split_place_text("C:\\a\\b.rs:12");
    assert_eq!(
        (path.as_deref(), line, end),
        (Some("C:\\a\\b.rs"), Some(12), None)
    );
}

#[test]
fn an_object_place_may_name_its_path_as_file() {
    let mut p = entry(1, "src/a.rs");
    p["places"] = serde_json::json!([{"file": "src/b.rs", "line": 4}]);
    let json = serde_json::json!([p]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let places = &out.problems[0].places;
    assert_eq!(places.len(), 1, "{places:?}");
    assert_eq!((places[0].path.as_str(), places[0].line), ("src/b.rs", 4));
}

#[test]
fn a_place_with_a_path_and_no_usable_line_becomes_a_place_at_line_zero() {
    let mut p = entry(1, "src/a.rs");
    p["places"] = serde_json::json!(["src/a.rs", {"path": "src/b.rs"}]);
    let json = serde_json::json!([p]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let places = &out.problems[0].places;
    assert_eq!(places.len(), 2, "{places:?}");
    assert_eq!(places[0].path, "src/a.rs");
    assert_eq!(places[1].path, "src/b.rs");
    assert!(places.iter().all(|x| x.line == 0));
}

#[test]
fn places_that_are_not_a_list_are_ignored_with_a_note() {
    let mut p = entry(1, "src/a.rs");
    p["places"] = serde_json::json!("src/b.rs:3");
    let json = serde_json::json!([p]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert_eq!(out.problems.len(), 1);
    assert!(out.problems[0].places.is_empty());
    assert_eq!(out.notes.len(), 1);
}

#[test]
fn places_are_not_written_as_also_locations_by_the_reader() {
    // Each place becomes a sibling row in the runner (A11); the reader leaves `also_locations`
    // empty.
    let mut p = problem_for(1, "missing authorization");
    p.places = vec![super::reply::ProblemPlace {
        path: "src/b.rs".into(),
        line: 3,
        end_line: None,
        own: None,
    }];
    let (findings, _) = to_findings("acme/app", "p1", &[p], &BTreeMap::new(), &HashSet::new());
    assert_eq!(findings.len(), 1);
    assert!(findings[0].also_locations.is_empty());
}

#[test]
fn a_not_a_problem_here_answer_is_parsed_with_its_place_and_reason() {
    let checklist = serde_json::json!({"answers": [
        {"rule": "arch-alpha-1", "answer": "not_a_problem_here",
         "place": {"path": "src/a.rs", "line": 3}, "reason": "Checked by the caller."}
    ]})
    .to_string();
    let out = parse_outputs(&outputs(&[("checklist.json", checklist)]), &piece_files());
    let file = out.checklist.expect("parsed");
    assert_eq!(file.answers[0].kind, AnswerKind::NotAProblemHere);
    assert_eq!(file.answers[0].places[0].path, "src/a.rs");
    assert_eq!(file.answers[0].places[0].line, Some(3));
    assert_eq!(
        file.answers[0].reason.as_deref(),
        Some("Checked by the caller.")
    );
}

#[test]
fn a_not_a_problem_here_answer_without_a_place_or_a_reason_is_unusable() {
    for bad in [
        serde_json::json!({"rule": "R-1", "answer": "not_a_problem_here", "reason": "x"}),
        serde_json::json!({"rule": "R-1", "answer": "not_a_problem_here", "place": "src/a.rs:1"}),
    ] {
        let text = serde_json::json!({"answers": [bad]}).to_string();
        let out = parse_outputs(&outputs(&[("checklist.json", text)]), &piece_files());
        assert!(out.checklist.is_none());
        assert!(!out.unusable.is_empty());
    }
}

#[test]
fn a_not_applicable_answer_keeps_an_optional_reason_and_needs_none() {
    let checklist = serde_json::json!({"answers": [
        {"rule": "arch-alpha-1", "answer": "not_applicable", "reason": "No HTTP code here."},
        {"rule": "arch-beta-1", "answer": "not_applicable"}
    ]})
    .to_string();
    let out = parse_outputs(&outputs(&[("checklist.json", checklist)]), &piece_files());
    let file = out.checklist.expect("parsed");
    assert_eq!(file.answers[0].kind, AnswerKind::NotApplicable);
    assert_eq!(
        file.answers[0].reason.as_deref(),
        Some("No HTTP code here.")
    );
    assert_eq!(file.answers[1].kind, AnswerKind::NotApplicable);
    assert_eq!(file.answers[1].reason, None);
}

#[test]
fn a_problem_with_a_business_field_keeps_it() {
    let mut e = entry(1, "src/a.rs");
    e["business"] = serde_json::json!("Records can be deleted by people who should not.");
    let json = serde_json::json!([e]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(
        out.problems[0].business,
        "Records can be deleted by people who should not."
    );
}

#[test]
fn a_problem_without_a_business_field_or_with_a_blank_one_is_kept_with_no_business_text() {
    let mut blank = entry(2, "src/b.rs");
    blank["business"] = serde_json::json!("   ");
    let mut wrong_kind = entry(3, "src/b.rs");
    wrong_kind["business"] = serde_json::json!(7);
    let json = serde_json::json!([entry(1, "src/a.rs"), blank, wrong_kind]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems.len(), 3);
    assert!(out.problems.iter().all(|p| p.business.is_empty()));
}

#[test]
fn the_row_carries_the_business_text_cleaned_for_the_client() {
    let mut p = problem_for(1, "x y");
    p.business = "Data can quietly go wrong \u{2014} and nobody sees it.".into();
    let (findings, _) = to_findings("acme/app", "k", &[p], &BTreeMap::new(), &HashSet::new());
    let text = findings[0]
        .captures
        .get("finder-business")
        .expect("the business text rides on the row");
    assert!(!text.contains('\u{2014}'), "{text}");
    assert!(text.contains("quietly go wrong"));
    // A problem with no business text carries no capture at all.
    let (plain, _) = to_findings(
        "acme/app",
        "k",
        &[problem_for(2, "x y")],
        &BTreeMap::new(),
        &HashSet::new(),
    );
    assert!(!plain[0].captures.contains_key("finder-business"));
}

#[test]
fn the_row_carries_the_technical_reason_on_its_own() {
    let (findings, _) = to_findings(
        "acme/app",
        "k",
        &[problem_for(1, "x y")],
        &BTreeMap::new(),
        &HashSet::new(),
    );
    assert_eq!(
        findings[0].captures.get("finder-why").map(String::as_str),
        Some("Any caller can delete any record.")
    );
}

#[test]
fn unsure_why_is_read_tolerantly_and_rides_on_the_row_cleaned() {
    let mut with = entry(1, "src/a.rs");
    with["sure"] = serde_json::json!("unsure");
    with["unsure_why"] =
        serde_json::json!("The caller may be checked elsewhere \u{2014} not shown.");
    let mut blank = entry(2, "src/b.rs");
    blank["sure"] = serde_json::json!("unsure");
    blank["unsure_why"] = serde_json::json!("  ");
    let mut odd = entry(3, "src/b.rs");
    odd["unsure_why"] = serde_json::json!(5);
    let json = serde_json::json!([with, blank, odd, entry(4, "src/a.rs")]).to_string();
    let out = parse_outputs(&outputs(&[("problems-1.json", json)]), &piece_files());
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems.len(), 4);
    assert!(out.problems[0].unsure_why.contains("checked elsewhere"));
    assert!(out.problems[1..].iter().all(|p| p.unsure_why.is_empty()));

    let (findings, _) = to_findings(
        "acme/app",
        "k",
        &out.problems,
        &BTreeMap::new(),
        &HashSet::new(),
    );
    let text = findings[0]
        .captures
        .get("finder-unsure-why")
        .expect("capture");
    assert!(
        text.contains("checked elsewhere") && !text.contains('\u{2014}'),
        "{text}"
    );
    assert!(!findings[1].captures.contains_key("finder-unsure-why"));
}

#[test]
fn a_valid_file_of_forty_one_problems_is_read_in_full() {
    let many: Vec<serde_json::Value> = (1..=41).map(|n| entry(n, "src/a.rs")).collect();
    let out = parse_outputs(
        &outputs(&[("problems-1.json", serde_json::json!(many).to_string())]),
        &piece_files(),
    );
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems.len(), 41);
}

#[test]
fn an_invalid_file_of_forty_one_is_still_refused_with_its_reason() {
    let mut many: Vec<serde_json::Value> = (1..=41).map(|n| entry(n, "src/a.rs")).collect();
    many[40] = serde_json::json!({"n": 41, "path": "src/a.rs", "line": 3, "description": "x"});
    let out = parse_outputs(
        &outputs(&[("problems-1.json", serde_json::json!(many).to_string())]),
        &piece_files(),
    );
    assert!(out.problems.is_empty());
    assert!(
        out.unusable[0].reason.contains("entry 41"),
        "{:?}",
        out.unusable
    );
}

#[test]
fn a_refused_file_names_every_missing_field_and_every_bad_entry() {
    let bare =
        |n: u32| serde_json::json!({"n": n, "path": "src/a.rs", "line": 3, "description": "x"});
    let out = parse_outputs(
        &outputs(&[(
            "problems-1.json",
            serde_json::json!([bare(1), bare(2)]).to_string(),
        )]),
        &piece_files(),
    );
    let reason = &out.unusable[0].reason;
    for field in [
        "severity", "title", "code", "what", "why", "fix", "sure", "effort", "label",
    ] {
        assert!(reason.contains(&format!("`{field}`")), "{field}: {reason}");
    }
    assert!(
        reason.contains("entry 1") && reason.contains("entry 2"),
        "{reason}"
    );
}

/// Rules that report the same place have a fixed speaker (#1221, 2026-12-22): the finding of one
/// problem cited to several of them stands under it, whatever the model cited first.
#[test]
fn of_rules_that_report_the_same_place_the_groups_first_one_takes_the_finding() {
    let plain = |id: &str| bounded_rule(id, None, None);
    let cases: [(&[&str], &str); 3] = [
        (
            &[
                "ARCH-REPO-PER-AGGREGATE-1",
                "ARCH-SERVICE-DI-1",
                "ARCH-STRICT-LAYERING-1",
            ],
            "ARCH-STRICT-LAYERING-1",
        ),
        (
            &[
                "ARCH-TOKEN-REFRESH-ROTATION-1",
                "SUPABASE-AUTH-SESSION-LIFETIME-1",
            ],
            "SUPABASE-AUTH-SESSION-LIFETIME-1",
        ),
        // The Supabase rule is not selected: the general one speaks.
        (
            &["ARCH-TOKEN-REFRESH-ROTATION-1"],
            "ARCH-TOKEN-REFRESH-ROTATION-1",
        ),
    ];
    for (rules, speaks) in cases {
        let checklist = super::checklist::Checklist {
            rules: rules.iter().map(|r| plain(r)).collect(),
            rule_index: false,
            place_texts: false,
        };
        let adopted: HashSet<String> = rules.iter().map(|r| r.to_string()).collect();
        let forward: Vec<_> = rules.iter().map(|r| cite(1, r)).collect();
        let backward: Vec<_> = rules.iter().rev().map(|r| cite(1, r)).collect();
        for cites in [forward, backward] {
            let map = citation_map(&checklist, &cites, &[]);
            let (findings, _) =
                to_findings("acme/app", "k", &[problem_for(1, "x y")], &map, &adopted);
            assert_eq!(findings[0].rule_id, speaks);
            assert_eq!(findings[0].also_matches.len(), rules.len() - 1);
        }
    }
}

/// The notes the agent keeps for itself are neither a problem nor a file to write again.
#[test]
fn the_agents_own_notes_are_never_read() {
    let problems = r#"[{"n": 9, "path": "src/a.rs", "line": 1, "severity": "high"}]"#;
    for text in [problems, "still to read: src/b.rs"] {
        let out = parse_outputs(
            &BTreeMap::from([("_camerata/out/notes.md".to_string(), text.to_string())]),
            &["src/a.rs".to_string()],
        );
        assert!(out.problems.is_empty() && out.leads.is_empty(), "{out:?}");
        assert!(out.unusable.is_empty() && out.notes.is_empty(), "{out:?}");
        assert_eq!(out.problems_files, 0);
    }
}
