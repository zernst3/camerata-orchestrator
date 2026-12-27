//! A rule that only notes which way the app does it (`note_only` in its file): it reports nothing,
//! the note stays, and a real fault that was filed under it lives on elsewhere.

use super::choice_rules::{
    corpus_of, is_plain_problem, labeled, only_a_way, place, review, split, wrong_at, RULE,
};
use super::*;
use crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
use camerata_rules::{EnforcementKind, RuleKind};

/// The rule of the choice tests, with or without the mark.
fn corpus(note_only: bool) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for r in corpus_of(RuleKind::Decision, EnforcementKind::Structured).iter() {
        let mut r = r.clone();
        r.note_only = note_only && r.id_str() == RULE;
        set.push(r);
    }
    set
}

/// The same rule, and the text of its first way names a fault, as the rules of the library do.
fn corpus_naming_a_fault(note_only: bool) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for r in corpus(note_only).iter() {
        let mut r = r.clone();
        if r.id_str() == RULE {
            r.options[0]
                .directive
                .push_str(" It is medium when an image has no size.");
            assert!(crate::choice_rules::names_a_fault(&r));
        }
        set.push(r);
    }
    set
}

/// Two thirds use one way and the rest another, each way evenly, or one way alone.
fn seen() -> Vec<(&'static str, Value)> {
    vec![
        (
            "two thirds",
            json!([{"id": "primitive", "count": 6, "places": [place(2)]},
                   {"id": "hotlink", "count": 2, "places": [place(5)]}]),
        ),
        (
            "a mix",
            json!([{"id": "primitive", "count": 3, "places": [place(2)]},
                   {"id": "hotlink", "count": 3, "places": [place(5)]}]),
        ),
        (
            "one way",
            json!([{"id": "hotlink", "count": 6, "places": [place(2), place(5)]}]),
        ),
    ]
}

fn notes(rows: &[crate::onboard::Finding]) -> Vec<&crate::onboard::Finding> {
    rows.iter()
        .filter(|f| f.rule_id == RULE && !is_plain_problem(f))
        .collect()
}

#[tokio::test]
async fn it_reports_nothing_and_its_note_stays() {
    // The control: the same answers under a choice rule that does report.
    let r = review(&corpus(false), seen()[0].1.clone(), vec![], None).await;
    assert!(split(&r).0.iter().any(is_plain_problem));
    for (name, options) in seen() {
        for chosen in [None, Some("primitive")] {
            for problems in [
                vec![],
                vec![only_a_way(labeled(wrong_at(5, "medium"), RULE))],
            ] {
                let at = format!("{name}, {chosen:?}, {} problems", problems.len());
                let asked = problems.len();
                let r = review(&corpus(true), options.clone(), problems, chosen).await;
                let (kept, refused) = split(&r);
                assert!(!kept.iter().any(is_plain_problem), "{at}: {kept:?}");
                // What the reviewer itself calls another way is refused, and it is kept and counted.
                assert_eq!(refused, asked, "{at}");
                let note = notes(&kept);
                assert_eq!(note.len(), 1, "{at}: {kept:?}");
                assert!(note[0].detail.contains(crate::note_only::NOTE), "{at}");
            }
        }
    }
}

#[tokio::test]
async fn a_real_fault_filed_under_it_lives_on_under_an_id_of_its_own() {
    for (name, options) in seen() {
        for severity in ["critical", "high", "medium", "low"] {
            for line in [2, 3, 5] {
                for label in [RULE, "missing check"] {
                    let at = format!("{name}, {severity}, line {line}, {label}");
                    let p = labeled(wrong_at(line, severity), label);
                    let r = review(&corpus(true), options.clone(), vec![p], None).await;
                    let (kept, refused) = split(&r);
                    assert_eq!(refused, 0, "{at}");
                    let faults: Vec<_> = kept.iter().filter(|f| is_plain_problem(f)).collect();
                    assert_eq!(faults.len(), 1, "{at}: {kept:?}");
                    let f = faults[0];
                    let (id, held) = if label == RULE {
                        (format!("AI-{RULE}"), true)
                    } else {
                        ("AI-MISSING-CHECK".to_string(), false)
                    };
                    assert_eq!((&f.rule_id, f.line), (&id, line), "{at}");
                    assert_eq!(f.severity, severity, "{at}");
                    assert_eq!(f.needs_review, held, "{at}: {f:?}");
                    assert_eq!(notes(&kept).len(), 1, "{at}: the note went: {kept:?}");
                }
            }
        }
    }
}

/// A severe problem of which the reviewer says that it is only another way says two things at once.
#[tokio::test]
async fn a_severe_claim_about_another_way_is_held_and_not_refused() {
    let p = only_a_way(labeled(wrong_at(5, "high"), RULE));
    let r = review(&corpus(true), seen()[0].1.clone(), vec![p], None).await;
    let (kept, refused) = split(&r);
    assert_eq!(refused, 0);
    assert!(kept
        .iter()
        .any(|f| is_plain_problem(f) && f.needs_review && f.severity == "high"));
}

/// A fault that the text of a choice rule names stays under that rule. Under a rule that only notes
/// the way it doesn't: the fault gets an id of its own, and only the note is left under the rule.
#[tokio::test]
async fn a_fault_that_its_text_names_leaves_it_too() {
    use crate::ai_audit::agent_finder::reply::{
        FINDER_NAMED_FAULT_CAPTURE, FINDER_PROBLEM_CAPTURE,
    };
    let under_the_rule = |kept: &[crate::onboard::Finding]| {
        kept.iter()
            .filter(|f| f.rule_id == RULE && is_plain_problem(f))
            .count()
    };
    for (name, options) in seen() {
        for line in [2, 3, 5] {
            let at = format!("{name}, line {line}");
            let p = labeled(wrong_at(line, "medium"), RULE);
            // The control: a rule that does report keeps its named fault.
            let reports = corpus_naming_a_fault(false);
            let r = review(&reports, options.clone(), vec![p.clone()], None).await;
            let (kept, _) = split(&r);
            let stays = |f: &&crate::onboard::Finding| {
                f.rule_id == RULE && f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
            };
            assert_eq!(kept.iter().filter(stays).count(), 1, "{at}: the control");

            let r = review(&corpus_naming_a_fault(true), options.clone(), vec![p], None).await;
            let (kept, refused) = split(&r);
            assert_eq!(refused, 0, "{at}");
            assert_eq!(under_the_rule(&kept), 0, "{at}: {kept:?}");
            let faults: Vec<_> = kept.iter().filter(|f| is_plain_problem(f)).collect();
            assert_eq!(faults.len(), 1, "{at}: {kept:?}");
            assert_eq!(faults[0].rule_id, format!("AI-{RULE}"), "{at}");
            assert!(
                !faults[0].captures.contains_key(FINDER_NAMED_FAULT_CAPTURE),
                "{at}: it carries the mark of the rule it left"
            );
            assert_eq!(notes(&kept).len(), 1, "{at}: the note went: {kept:?}");
        }
    }
}

/// A problem that names a fault of a choice rule moves to the next rule it was cited to when it fits
/// there. A rule that only notes the way is never that rule: the fault stays where it is named, and
/// where the place departs from the standard too.
#[tokio::test]
async fn a_named_fault_never_moves_to_a_rule_that_only_notes_the_way() {
    use super::named_faults::{corpus_of, place, NAMES_A_FAULT, RULE as NAMING};
    const NOTES: &str = "ACME-STYLE-1";
    let with_a_note = |note_only: bool| {
        let mut set = corpus_of(NAMES_A_FAULT, None);
        let mut r = corpus_naming_a_fault(note_only)
            .get_by_id(RULE)
            .expect("the rule of these tests")
            .clone();
        r.id = camerata_rules::bare_rule(NOTES, "universal").id;
        set.push(r);
        set
    };
    for (name, seen, departs) in [
        ("a mix", [3, 3], false),
        ("mostly the default", [5, 1], true),
    ] {
        for note_only in [true, false] {
            let at = format!("{name}, only notes: {note_only}");
            let corpus = with_a_note(note_only);
            let p = labeled(wrong_at(2, "high"), "repeated request");
            let answers = vec![
                json!({"rule": NAMING, "answer": "problems", "problems": [1], "options": [
                    {"id": "services", "count": seen[0], "places": [place(3)]},
                    {"id": "components", "count": seen[1], "places": [place(2)]}]}),
                // No way was counted here, so the rule has no record, and a problem cited to a rule
                // with no record fits there.
                json!({"rule": NOTES, "answer": "problems", "problems": [1]}),
            ];
            let agent = ScriptedAgent::new(full_script(
                &[("src/a.rs", 6), ("src/b.rs", 4)],
                vec![p],
                vec![],
                answers,
            ));
            let rules = [
                AuditRule::new(NAMING, "Requests stand in services."),
                AuditRule::new(NOTES, "Images use the primitive."),
            ];
            let rows = run_with(&agent, &repo_files(), &rules, &corpus, &options())
                .await
                .0;
            // The control keeps the engine's own row at the departing place as well.
            let faults: Vec<_> = rows
                .iter()
                .filter(|f| f.captures.contains_key(FINDER_PROBLEM_CAPTURE))
                .collect();
            let under: Vec<&str> = faults.iter().map(|f| f.rule_id.as_str()).collect();
            let expect = if note_only { NAMING } else { NOTES };
            assert_eq!(under, vec![expect], "{at} (departs: {departs}): {rows:?}");
            assert_eq!(faults[0].severity, "high", "{at}");
        }
    }
}
