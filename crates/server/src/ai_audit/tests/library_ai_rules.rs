//! The library has rules whose ids start with `AI-`, the mark that also stands before a name the
//! model made up. A row under such a rule is a row of the library through every step of a run,
//! and a made-up name is still handled as one.

use super::*;
use crate::engine_discard::{reason_of, RestoredKeys, NO_CONVENTION, RULE_NOT_APPLICABLE};
use crate::review_tree::{collapse_identical, family_of, place_row, ToolMap};

/// A rule of the library that is about security.
const LIBRARY: &str = "AI-APP-SEARCH-SCOPED-1";
/// A rule of the library that is not.
const LIBRARY_HYGIENE: &str = "AI-APP-FAILURE-HANDLED-1";
const MADE_UP: &str = "AI-RETRY-STORM";

fn at(rule_id: &str) -> Finding {
    let mut f = site_finding(
        rule_id,
        "src/search.ts",
        12,
        "high",
        "index.query({ vector })",
    );
    f.detail = "The search reads every customer. Its filter is missing.".to_string();
    f
}

#[test]
fn library_ai_rule_rows_have_the_family_and_the_place_of_their_rule() {
    let tools = ToolMap::builtin();
    let library = at(LIBRARY);
    assert_eq!(family_of(&library, &tools), LIBRARY);
    let place = place_row(&library, &tools);
    assert_eq!(place.rule, format!("rule:{LIBRARY}"));
    assert_eq!(place.rule_label, LIBRARY);

    let made_up = at(MADE_UP);
    assert_eq!(family_of(&made_up, &tools), format!("ai:{MADE_UP}"));
    let place = place_row(&made_up, &tools);
    assert_eq!(place.rule, "rule:ai/uncategorised");
    assert_eq!(place.rule_label, "Model-named: uncategorised");
}

/// The checker's row and the reviewer's row for one rule at one place are one row, and the
/// checker's survives, as for every rule of the library.
#[test]
fn library_ai_rule_rows_of_a_checker_and_the_reviewer_become_one() {
    let id = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";
    let checker = at(id);
    let mut reviewer = at(id);
    reviewer.confidence = Some("high".to_string());
    assert_eq!(finding_origin(&checker), Origin::Deterministic);
    assert_eq!(finding_origin(&reviewer), Origin::AdoptedAi);
    let rows = collapse_identical(vec![reviewer, checker], &ToolMap::builtin()).rows;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].confidence, None, "the checker's row survives");

    assert_eq!(finding_origin(&at(MADE_UP)), Origin::InventedAi);
}

/// No prose throws out a row that a rule of the library stands behind.
#[test]
fn library_ai_rule_rows_are_never_thrown_out_for_their_wording() {
    let discard = |id: &str| {
        let mut f = at(id);
        f.detail = "A title \u{2014} Discard this finding.".to_string();
        f
    };
    let mut rows = vec![discard(LIBRARY), discard(MADE_UP)];
    assert_eq!(
        mark_discarded_invented_rows("acme/chat", &mut rows, &RestoredKeys::default()),
        1
    );
    assert!(!crate::engine_discard::is_discarded(&rows[0]));
    assert!(crate::engine_discard::is_discarded(&rows[1]));

    let read = |id: &str| crate::junk_finding::classify_row(id, "A title", "x", "n/a");
    assert!(read(LIBRARY).discard.is_empty());
    assert!(!read(MADE_UP).discard.is_empty());
}

/// The words of a message move the severity of a security rule and of a made-up name, whose
/// message is all it has. They don't move a rule of the library on another subject.
#[test]
fn library_ai_rule_rows_take_their_severity_steps_from_their_rule() {
    assert!(floor_may_apply(&at(LIBRARY)));
    assert!(!is_convention_rule_row(&at(LIBRARY)));
    assert!(!floor_may_apply(&at(LIBRARY_HYGIENE)));
    assert!(is_convention_rule_row(&at(LIBRARY_HYGIENE)));

    assert!(floor_may_apply(&at(MADE_UP)));
    assert!(!is_convention_rule_row(&at(MADE_UP)));
}

/// Each rule on AI features that is about access, secrets or text that steers the model counts
/// as security, so a verdict can raise its row as far as the rule allows.
#[test]
fn library_ai_rules_on_security_count_as_security() {
    for id in [
        "AI-APP-DELETED-CONTENT-LEAVES-INDEX-1",
        "AI-APP-ENDPOINT-CALLER-CHECK-1",
        "AI-APP-MODEL-OUTPUT-CHECKED-1",
        "AI-APP-MODEL-USE-BOUNDED-1",
        "AI-APP-NO-BROWSER-PROVIDER-CALLS-1",
        "AI-APP-NO-DANGEROUS-SETTINGS-1",
        "AI-APP-OUTSIDE-TEXT-IS-DATA-1",
        "AI-APP-PROMPT-DATA-MINIMAL-1",
        "AI-APP-SEARCH-SCOPED-1",
        "AI-APP-THREE-RISKS-APART-1",
        "AI-APP-TOOLS-ACT-AS-USER-1",
        "AI-APP-TOOLS-ASK-FIRST-1",
    ] {
        assert!(rule_id_is_security(id), "{id}");
    }
    for id in [
        "AI-APP-ANSWER-FITS-APP-DATA-1",
        "AI-APP-FAILURE-HANDLED-1",
        "AI-APP-ONE-EMBEDDING-MODEL-1",
        "AI-APP-PRIVACY-NOTICE-NAMES-AI-1",
    ] {
        assert!(!rule_id_is_security(id), "{id}");
    }
}

/// A row under a rule that doesn't apply to the project, or that has no convention there, is
/// set aside, also when the rule's own id starts with `AI-`.
#[tokio::test]
async fn library_ai_rule_strays_are_set_aside_with_their_rule() {
    let canned = r#"{
            "recommendations": [
                {"rule_id": "AI-APP-SEARCH-SCOPED-1", "applicable": false,
                 "recommendation_reasoning": "no evidence of a search over documents anywhere"},
                {"rule_id": "AI-APP-FAILURE-HANDLED-1", "applicable": true, "no_convention": true,
                 "observed_options": [{"option_id": "opt-a", "sites": 3},
                                       {"option_id": "opt-b", "sites": 2}],
                 "evidence": "src/lib.rs:1, both patterns in one file",
                 "recommendation_reasoning": "three sites do A, two do B, no majority"}
            ],
            "findings": [
                {"rule": "AI-APP-SEARCH-SCOPED-1", "severity": "medium", "title": "stray one",
                 "path": "src/na.rs", "line": 1, "code": "fn na() { old(); }", "detail": "stray"},
                {"rule": "AI-APP-FAILURE-HANDLED-1", "severity": "high", "title": "stray two",
                 "path": "src/lib.rs", "line": 1, "code": "fn handler() { b_way(); }",
                 "detail": "stray per-site claim"}
            ],
            "proposed_rules": []
        }"#;
    let llm = StubCompleter {
        text: canned.to_string(),
    };
    let files = vec![
        ("src/na.rs".to_string(), "fn na() { old(); }\n".to_string()),
        (
            "src/lib.rs".to_string(),
            "fn handler() { b_way(); }\n".to_string(),
        ),
    ];
    let selected = [LIBRARY, LIBRARY_HYGIENE].map(|id| (id.to_string(), "Do it.".to_string()));
    let alternatives =
        [LIBRARY, LIBRARY_HYGIENE].map(|id| two_option_alternatives(id, Some("opt-a")));
    let (findings, ..) = audit_repo(
        &llm,
        "me/api",
        &files,
        &crate::scan_routing::rules_from_pairs(&selected),
        &alternatives,
        &std::collections::HashMap::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None,
        None,
    )
    .await
    .expect("stub completer never errors");
    let reason = |path: &str| {
        let row = findings.iter().find(|f| f.path == path).expect(path);
        reason_of(row).map(str::to_string)
    };
    assert_eq!(reason("src/na.rs").as_deref(), Some(RULE_NOT_APPLICABLE));
    assert_eq!(reason("src/lib.rs").as_deref(), Some(NO_CONVENTION));
}
