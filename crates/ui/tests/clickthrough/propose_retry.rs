//! #1187 (A4): a failed Propose rules says why and offers Retry, and what the operator chose
//! before the failure is still chosen after it and after the retry.
//!
//! Propose rules reads the repositories and calls no model, so the failure is forced where the
//! desktop meets the server: the app server's `ScanFaults` answers the next `POST
//! /api/onboard/scan` with a status (see `app_server.rs`); the repository that cannot be read is
//! real: its folder is moved away, and the real server refuses. Everything else is the real app: the
//! real server, the real page, a real click on Propose rules and on Retry. No model is called.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{get_json, Seed, Stack};

/// A failure forced where the desktop meets the server, and what the operator must read for it.
/// Only the causes that are hard to produce for real are forced: a dropped service, a stalled
/// one and a status nobody planned for. (No model key and a refusing model cannot happen on this
/// route today, so nothing here fakes them.)
struct Case {
    status: u16,
    body: &'static str,
    cause: &'static str,
    says: &'static str,
}

const FORCED: [Case; 3] = [
    Case {
        status: 503,
        body: "{}",
        cause: "network",
        says: "could not be reached",
    },
    Case {
        status: 504,
        body: "{}",
        cause: "timeout",
        says: "took too long",
    },
    Case {
        status: 500,
        body: "disk on fire",
        cause: "unknown",
        says: "disk on fire",
    },
];

/// Open the seeded project on its Inspection screen and browse to its repository, as a person does.
fn with_the_repository_added() -> Stack {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack
}

/// What the operator chose and was shown, from a saved draft: the repositories, the proposed
/// rules, the rule selection and the options chosen. The rest of the draft (view state and
/// timestamps the screen keeps saving) may move on its own.
fn what_was_chosen(draft: &serde_json::Value) -> serde_json::Value {
    json!({
        "repos": draft["scan"]["repos"],
        "proposed_rules": draft["scan"]["proposed_rules"],
        "repo_selection": draft["repo_selection"],
        "chosen": draft["chosen"],
    })
}

/// How many times the screen has asked the server to save the onboarding draft (the saves the
/// request log shows since `mark`).
fn draft_saves_since(stack: &Stack, mark: usize) -> usize {
    stack
        .requests_since(mark)
        .iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/draft")
        .count()
}

/// How many times the screen asked the server to clear the saved draft since `mark`.
fn draft_clears_since(stack: &Stack, mark: usize) -> usize {
    stack
        .requests_since(mark)
        .iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/draft/clear")
        .count()
}

/// Wait for the screen to save the draft that holds the proposal, and return what was chosen in
/// it. The wait is on the request log and on the draft the server holds, never on a stretch of
/// time: the screen saves when the proposal arrives (the selection still empty) and again once
/// the recommended rules are selected, so the draft is ready when the log shows a save since
/// `mark` and the server's copy holds a selection. `mark` is taken before the press that
/// proposes the rules.
fn saved_draft_with_selection(stack: &Stack, mark: usize) -> serde_json::Value {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let saved = draft_saves_since(stack, mark);
        let draft = saved_draft(stack);
        let selected = draft["repo_selection"]
            .as_object()
            .is_some_and(|by_repo| by_repo.values().any(|ids| ids != &json!([])));
        if saved > 0 && selected {
            return what_was_chosen(&draft);
        }
        assert!(
            std::time::Instant::now() < until,
            "the screen never saved the proposal's draft with its selection (saves since the press: \
             {saved}); the server holds: {}",
            draft["repo_selection"]
        );
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// Say which parts of what was chosen differ, so a failure names them.
fn assert_same_choices(now: &serde_json::Value, before: &serde_json::Value, what: &str) {
    let differing: Vec<&str> = ["repos", "proposed_rules", "repo_selection", "chosen"]
        .into_iter()
        .filter(|k| now[*k] != before[*k])
        .collect();
    assert!(
        differing.is_empty(),
        "{what}: these parts of the saved draft changed: {differing:?}\nbefore: {}\nnow: {}",
        before["repo_selection"],
        now["repo_selection"]
    );
}

/// What the page shows for a failed attempt: the cause the notice carries and its sentence.
fn notice(stack: &Stack) -> (String, String) {
    (
        stack.js_string("document.querySelector('.propose-failure').dataset.cause"),
        stack.text(".propose-failure-text"),
    )
}

#[test]
fn each_failed_propose_says_why_and_retry_proposes_the_rules() {
    let stack = with_the_repository_added();
    let faults = &stack.app_server().scan_faults;

    for case in &FORCED {
        faults.fail_next(case.status, case.body);
        stack.click(".onboard-cta", "Propose rules");
        stack.wait_text(".propose-failure-text", case.says);
        let (cause, text) = notice(&stack);
        assert_eq!(cause, case.cause, "{text}");
        assert!(
            text.to_lowercase().contains("retry") && !text.to_lowercase().contains("scan"),
            "a plain sentence with a next step, in the word inspection: {text}"
        );
        // Nothing was proposed, and the button is not stuck on Proposing.
        stack.wait_text(".onboard-cta", "Propose rules");
        assert_eq!(
            stack.js_string("String(T.count('[data-tour=\"run-inspection\"]'))"),
            "0"
        );
        assert_eq!(faults.pending(), 0, "the forced answer was used");
    }

    // Retry, with the server answering for real now: the failure goes and the rules are proposed.
    stack.click(".propose-retry", "Retry");
    stack.wait_for(
        "the proposed rules",
        "T.count('[data-tour=\"run-inspection\"]') > 0",
    );
    assert_eq!(
        stack.js_string("String(T.count('.propose-failure'))"),
        "0",
        "a successful retry clears the failure"
    );
    stack.assert_no_model_calls();
}

#[test]
fn a_repository_folder_that_is_gone_is_refused_for_real_and_retry_works_once_it_is_back() {
    let stack = with_the_repository_added();
    // The folder goes away between adding the repository and proposing its rules.
    let gone = stack.clone.with_extension("moved-away");
    std::fs::rename(&stack.clone, &gone).expect("the clone moves away");

    stack.click(".onboard-cta", "Propose rules");
    stack.wait_text(".propose-failure-text", "is not a local git clone");
    let (cause, text) = notice(&stack);
    assert_eq!(cause, "refused", "{text}");
    assert!(
        text.contains("acme/portal"),
        "the sentence names the repository: {text}"
    );
    assert!(text.contains("press Retry"), "{text}");
    assert_eq!(
        stack.js_string("String(T.count('[data-tour=\"run-inspection\"]'))"),
        "0",
        "nothing was proposed"
    );

    // Retry while it is still gone: the same refusal, never silence.
    stack.click(".propose-retry", "Retry");
    stack.wait_text(".propose-failure-text", "is not a local git clone");

    // The folder is back: Retry proposes the rules and the notice goes.
    std::fs::rename(&gone, &stack.clone).expect("the clone is put back");
    stack.click(".propose-retry", "Retry");
    stack.wait_for(
        "the proposed rules",
        "T.count('[data-tour=\"run-inspection\"]') > 0",
    );
    assert_eq!(stack.js_string("String(T.count('.propose-failure'))"), "0");
    stack.assert_no_model_calls();
}

/// The saved onboarding draft: what holds the operator's chosen rules between visits. `null` until
/// the screen has saved one.
fn saved_draft(stack: &Stack) -> serde_json::Value {
    get_json(&format!("{}/api/onboard/draft", stack.server))
}

#[test]
fn the_rules_on_screen_and_the_saved_draft_survive_a_failed_propose_and_its_retry() {
    let stack = with_the_repository_added();
    let first_press = stack.mark();
    stack.click(".onboard-cta", "Propose rules");
    stack.wait_for(
        "the proposed rules",
        "T.count('[data-tour=\"run-inspection\"]') > 0",
    );
    // The screen saves the draft as the operator works: wait for the save that holds the proposal.
    let before = saved_draft_with_selection(&stack, first_press);
    assert!(
        before["repo_selection"].is_object() && before["proposed_rules"].is_array(),
        "the draft holds the proposal and its selection: {}",
        before["repo_selection"]
    );

    // Propose again, and it fails: the notice shows and nothing the operator had is lost.
    stack.app_server().scan_faults.fail_next(503, "{}");
    let failed_press = stack.mark();
    stack.click(".onboard-cta", "Propose rules");
    stack.wait_text(".propose-failure-text", "could not be reached");
    assert!(
        stack.js_bool("T.count('[data-tour=\"run-inspection\"]') > 0"),
        "the proposed rules are still on screen"
    );
    // The handler clears the draft (if it ever does) before it asks the server, so by the time the
    // notice is up the draft is final: read it once, and check the log for a clear.
    assert_eq!(
        draft_clears_since(&stack, failed_press),
        0,
        "a failed Propose rules asked the server to clear the saved draft"
    );
    assert_same_choices(
        &what_was_chosen(&saved_draft(&stack)),
        &before,
        "after the failed Propose rules",
    );

    // Retry succeeds, and the draft still holds what was chosen.
    let retry_press = stack.mark();
    stack.click(".propose-retry", "Retry");
    stack.wait_for(
        "the notice to go",
        "T.count('.propose-failure') === 0 && !document.querySelector('.onboard-cta[disabled]')",
    );
    assert!(stack.js_bool("T.count('[data-tour=\"run-inspection\"]') > 0"));
    assert_eq!(
        draft_clears_since(&stack, retry_press),
        0,
        "a Retry asked the server to clear the saved draft"
    );
    // The retry's proposal may be saved again (the screen saves when a proposal arrives): wait for
    // the draft to hold what was chosen, naming what differs if it never does.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let now = what_was_chosen(&saved_draft(&stack));
        if ["repos", "proposed_rules", "repo_selection", "chosen"]
            .into_iter()
            .all(|k| now[k] == before[k])
        {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "after the retry the saved draft never held what was chosen:\nbefore: {}\nnow: {}",
            before["repo_selection"],
            now["repo_selection"]
        );
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    stack.assert_no_model_calls();
}
