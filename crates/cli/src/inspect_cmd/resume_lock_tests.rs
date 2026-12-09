//! #885: the client lock on a resumed run's models, as the command line words it. A rule index
//! refusal names its own fix and carries nothing more; a model refusal still carries the command
//! line's model fix, once. Synthetic models only; nothing is called.

use super::*;
use camerata_server::ai_audit::agent_finder::FinderChoice;
use camerata_server::client_lock::RULE_INDEX_REFUSAL;

fn controls(finder: FinderChoice, rule_index: bool) -> camerata_server::cost_cap::RunControls {
    let mut c = camerata_server::cost_cap::RunControls {
        finder,
        ..Default::default()
    };
    c.review.finder_rule_index = rule_index;
    c
}

/// The whole message a command line resume refused for the rule index shows (#885 round 2): the
/// reason, then the resume's own fix. A resume reloads the saved arguments, so "leave out
/// --finder-rule-index" would be the wrong advice; so would the model fix.
const CLI_RESUME_RULE_INDEX_REFUSAL: &str = "This is a client engagement, so the agent finder's \
     rule index is refused: it is experimental and stays on internal runs until graded runs show \
     it finds as much as the whole checklist. Nothing was read and no model was called. The run \
     being resumed keeps the rule index it started with (on). Start a new run without \
     `--finder-rule-index`, or with `--internal` if this is your own development and not client \
     work.";

/// A run started internal with the rule index on, resumed as a client engagement on the API with
/// Anthropic models only: the rule index reason and the resume's own fix, with no model advice.
#[test]
fn a_rule_index_refusal_on_resume_carries_only_its_own_fix() {
    let why = resume_client_lock_refusal(
        true,
        ProjectBackend::Api,
        Some("claude-a"),
        Some("claude-a"),
        &[],
        &controls(FinderChoice::Agent, true),
    );
    assert_eq!(why.as_deref(), Some(CLI_RESUME_RULE_INDEX_REFUSAL));
}

/// A kept model the lock refuses: the reason, then the command line's model fix, once.
#[test]
fn a_model_refusal_on_resume_still_carries_the_model_fix() {
    let mut c = controls(FinderChoice::Agent, false);
    c.review.group_review_model = "vendor/x".to_string();
    let why = resume_client_lock_refusal(
        true,
        ProjectBackend::Api,
        Some("claude-a"),
        Some("claude-a"),
        &[],
        &c,
    )
    .expect("the kept model is refused");
    assert!(why.contains("vendor/x"), "{why}");
    assert!(why.ends_with(&format!(" {RESUME_MODEL_LOCK_FIX}")), "{why}");
    assert_eq!(why.matches(RESUME_MODEL_LOCK_FIX).count(), 1, "{why}");
    assert!(!why.contains(RULE_INDEX_REFUSAL), "{why}");
}

/// Both at once (a refused model and the rule index on): the lock checks models first, so the
/// model refusal is the one shown, with its fix after it.
#[test]
fn a_model_refusal_with_the_rule_index_on_carries_the_model_fix() {
    let mut c = controls(FinderChoice::Agent, true);
    c.review.group_review_model = "vendor/x".to_string();
    let why = resume_client_lock_refusal(
        true,
        ProjectBackend::Api,
        Some("claude-a"),
        Some("claude-a"),
        &[],
        &c,
    )
    .expect("the kept model is refused");
    assert!(why.contains("vendor/x"), "{why}");
    assert!(why.ends_with(&format!(" {RESUME_MODEL_LOCK_FIX}")), "{why}");
}

/// An internal resume is never refused by the lock.
#[test]
fn an_internal_resume_is_not_refused() {
    assert_eq!(
        resume_client_lock_refusal(
            false,
            ProjectBackend::Api,
            Some("claude-a"),
            Some("claude-a"),
            &[],
            &controls(FinderChoice::Agent, true),
        ),
        None
    );
}
