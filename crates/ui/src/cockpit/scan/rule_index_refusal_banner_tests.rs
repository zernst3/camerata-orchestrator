//! #885: a start or a resume refused for the agent finder's rule index. The real failure banner is
//! mounted with the server's own text. It shows the refusal heading and the whole message, and no
//! backend and models hint: the server text already carries its own fix, and the backend and models
//! advice would be wrong for this refusal.

use dioxus::prelude::*;

use super::*;
use crate::cockpit::long_text::words_shown;
use crate::delivery_notice::click_support::{escaped, Mounted};

/// What a cockpit resume refused for the rule index says (`RunModelsRefusal::worded`).
fn resume_refusal() -> String {
    format!(
        "{} {}",
        camerata_server::client_lock::RULE_INDEX_REASON,
        camerata_server::client_lock::APP_RESUME_RULE_INDEX_FIX
    )
}

#[component]
fn ResumeRefusal() -> Element {
    rsx! { ScanJobFailedBanner { message: Some(resume_refusal()) } }
}

#[component]
fn FreshStartRefusal() -> Element {
    rsx! {
        ScanJobFailedBanner { message: Some(camerata_server::client_lock::RULE_INDEX_REFUSAL.to_string()) }
    }
}

#[component]
fn ModelRefusal() -> Element {
    rsx! {
        ScanJobFailedBanner {
            message: Some("This is a client engagement, so every model must be an Anthropic API model.".to_string()),
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_resume_refused_for_the_rule_index_shows_its_fix_and_no_backend_hint() {
    let mut page = Mounted::mount(ResumeRefusal);
    page.pump(50).await;
    let html = page.html();
    assert!(html.contains("Refused for a client engagement"), "{html}");
    assert!(
        words_shown(&html).contains(&escaped(&resume_refusal())),
        "{html}"
    );
    assert!(!html.contains("onboard-gate-hint"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
async fn a_fresh_start_refused_for_the_rule_index_shows_its_fix_and_no_backend_hint() {
    let mut page = Mounted::mount(FreshStartRefusal);
    page.pump(50).await;
    let html = page.html();
    assert!(html.contains("Refused for a client engagement"), "{html}");
    assert!(
        words_shown(&html).contains(&escaped(camerata_server::client_lock::RULE_INDEX_REFUSAL)),
        "{html}"
    );
    assert!(!html.contains("onboard-gate-hint"), "{html}");
}

/// The model refusal keeps its hint: the advice fits when a model is what was refused.
#[tokio::test(flavor = "current_thread")]
async fn a_model_refusal_keeps_the_backend_and_models_hint() {
    let mut page = Mounted::mount(ModelRefusal);
    page.pump(50).await;
    let html = page.html();
    assert!(html.contains("Refused for a client engagement"), "{html}");
    assert!(html.contains("onboard-gate-hint"), "{html}");
}

/// The screen and the server agree on how a rule index refusal begins, for a fresh start and for a
/// resume, and the screen tells it from a model refusal.
#[test]
fn the_screen_matches_the_server_s_rule_index_refusal() {
    use camerata_server::client_lock::{RULE_INDEX_REASON, RULE_INDEX_REFUSAL};
    assert!(RULE_INDEX_REASON.starts_with(RULE_INDEX_PREFIX));
    assert!(RULE_INDEX_REFUSAL.starts_with(RULE_INDEX_PREFIX));
    assert_eq!(
        job_failure_kind(&resume_refusal()),
        JobFailureKind::RuleIndex
    );
    assert_eq!(
        job_failure_kind(RULE_INDEX_REFUSAL),
        JobFailureKind::RuleIndex
    );
    assert_eq!(
        job_failure_kind(
            "This is a client engagement, so every model must be an Anthropic API model."
        ),
        JobFailureKind::ClientLock
    );
    assert_eq!(JobFailureKind::RuleIndex.hint(), None);
}
