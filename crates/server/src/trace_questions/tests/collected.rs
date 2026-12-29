use super::super::collect;
use super::support::*;
use crate::ai_audit::agent_finder::reply::{
    FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::onboard::Finding;

fn with_capture(mut f: Finding, key: &str, value: &str) -> Finding {
    f.captures.insert(key.to_string(), value.to_string());
    f
}

fn rows(findings: &[Finding]) -> Vec<Vec<usize>> {
    collect(findings).into_iter().map(|q| q.rows).collect()
}

#[test]
fn rows_that_ask_the_same_are_one_question() {
    let why = "The producers of this event are not here.";
    let at = |path: &str, problem: &str, why: &str| {
        with_capture(open_at(path, 1, why), FINDER_PROBLEM_CAPTURE, problem)
    };
    // Two places of one problem, also in two files.
    let of_one = [at("a.ts", "1", why), at("b.ts", "1", why)];
    assert_eq!(rows(&of_one), [vec![0, 1]]);
    // Two problems of one file with one reason, however it is spelled.
    let same = [
        at("a.ts", "1", why),
        at("a.ts", "2", "the producers of this event are NOT here"),
    ];
    assert_eq!(rows(&same), [vec![0, 1]]);
    // One reason that names no code, in two files: it may be about two events.
    let two = [at("a.ts", "1", why), at("b.ts", "2", why)];
    assert_eq!(rows(&two), [vec![0], vec![1]]);
    // The same with the name of the event.
    let named = "The producers of `file/uploaded` are not here.";
    let named = [at("a.ts", "1", named), at("b.ts", "2", named)];
    assert_eq!(rows(&named), [vec![0, 1]]);
}

#[test]
fn problems_of_two_parts_or_repositories_with_one_number_are_two_questions() {
    let why = "The callers are not here.";
    let mut other = open_at("b.ts", 1, why);
    other = with_capture(other, FINDER_PIECE_CAPTURE, "src#2");
    let parts = [open_at("a.ts", 1, why), other];
    assert_eq!(rows(&parts), [vec![0], vec![1]]);
    let mut elsewhere = open_at("a.ts", 1, why);
    elsewhere.repo = "acme/api".to_string();
    let repos = [open_at("a.ts", 1, why), elsewhere];
    assert_eq!(rows(&repos), [vec![0], vec![1]]);
}

#[test]
fn only_an_unsure_row_of_an_agent_that_code_may_settle_is_asked() {
    let sure = with_capture(open_row(), FINDER_SURE_CAPTURE, "yes");
    let mut no_reason = open_row();
    no_reason.captures.remove(FINDER_UNSURE_WHY_CAPTURE);
    // What the engine holds for a person has a reason and no problem of an agent.
    let mut of_the_engine = open_row();
    of_the_engine.captures.remove(FINDER_PROBLEM_CAPTURE);
    let mut thrown_out = open_row();
    crate::engine_discard::mark(&mut thrown_out, "for a test");
    let all = [sure, no_reason, of_the_engine, thrown_out];
    assert_eq!(rows(&all), Vec::<Vec<usize>>::new());
}

#[test]
fn a_reason_that_only_a_person_can_settle_is_left_to_them() {
    let asked = |why: &str| !collect(&[open_at("a.ts", 1, why)]).is_empty();
    for why in [
        "Whether the bucket is public is set in the dashboard.",
        "This may be intended.",
        "The value that production holds shows only in the hosting console.",
    ] {
        assert!(!asked(why), "{why}");
    }
    for why in [
        "The producers of this event are outside this part.",
        "The helper may be called with a checked value elsewhere.",
        "Whether the gateway checks the key is not settled.",
        "It depends on who fills in the tenant.",
        "Intended or not, `buildPath` is not in this part.",
        "The dashboard calls this endpoint, and that code was not shown.",
    ] {
        assert!(asked(why), "{why}");
    }
}
