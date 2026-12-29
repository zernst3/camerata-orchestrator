//! The notice under a run control on a client engagement (#913).
//!
//! On a client engagement the server refuses PR feedback resolution, the branch update and the
//! investigation until the governed path for them is built (`camerata_server::client_run_hold`).
//! The controls stay visible and enabled, so each one explains itself: a click sends the request and
//! the server answers `409` with `{ "refused": "client_engagement_run", "message": ... }`. The
//! server's sentence appears directly under the control that was clicked. The sentence names the
//! run and the way on; nothing else is sent, no run starts and the stage does not move.

use crate::cockpit::long_text::RuleWords;
use dioxus::prelude::*;

/// The `refused` value the server puts in a run refusal (`client_run_hold::REFUSED`).
pub(crate) const REFUSED: &str = "client_engagement_run";

/// The fallback for a refusal whose body carries no message. The notice shown is always the
/// server's own `message` when there is one.
pub(crate) const FALLBACK: &str = "Not run. On a client engagement, this run waits for the governed path, which is not built yet: until it is, client engagements run only the development run. No model was called and nothing was written. To go on, use the development run, or turn off Client engagement in this project's Settings if this is your own development.";

/// The `data-control` mark of each run control (and so of the notice under it), which the click
/// tests find by. Plain constants, so each mark is a dynamic attribute the tests can see.
pub(crate) const CTRL_BEGIN_INVESTIGATION: &str = "begin-investigation";
pub(crate) const CTRL_RERUN_INVESTIGATION: &str = "rerun-investigation";
pub(crate) const CTRL_UPDATE_BRANCH: &str = "update-branch";
pub(crate) const CTRL_UPDATE_BRANCH_INPUT: &str = "update-branch-source";
pub(crate) const CTRL_RESOLVE_PR: &str = "resolve-pr";

/// The notice for a server answer, or `None` when the answer is not a run refusal: the refusal's
/// own `message`, else [`FALLBACK`].
pub(crate) fn refusal_notice(body: &serde_json::Value) -> Option<String> {
    if body.get("refused").and_then(|r| r.as_str()) != Some(REFUSED) {
        return None;
    }
    Some(
        body.get("message")
            .and_then(|m| m.as_str())
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(FALLBACK)
            .to_string(),
    )
}

/// The notice. `control` names the control it sits under (`data-control`, so a test finds the one
/// under the control it clicked). It wears the delivery notice's look (#785).
#[component]
pub(crate) fn RunHoldNotice(notice: String, control: String) -> Element {
    rsx! {
        div {
            class: "delivery-notice run-hold-notice",
            role: "status",
            "data-control": "run-hold-notice:{control}",
            p { class: "delivery-notice-text", RuleWords { text: notice } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_refusal_yields_the_servers_message() {
        let body = serde_json::json!({
            "ok": false, "refused": "client_engagement_run", "message": "Not run. Words.",
        });
        assert_eq!(refusal_notice(&body).as_deref(), Some("Not run. Words."));
    }

    #[test]
    fn a_refusal_without_a_message_falls_back() {
        let body = serde_json::json!({ "refused": "client_engagement_run" });
        assert_eq!(refusal_notice(&body).as_deref(), Some(FALLBACK));
    }

    #[test]
    fn any_other_answer_is_not_a_run_refusal() {
        for body in [
            serde_json::json!({ "error": "this UoW has no branch yet" }),
            serde_json::json!({ "reason": "live mode required" }),
            serde_json::json!({ "refused": "client_delivery", "message": "Not sent." }),
            serde_json::json!(null),
        ] {
            assert_eq!(refusal_notice(&body), None, "{body}");
        }
    }

    /// The UI and the server agree on the token and the fallback is the server's own sentence.
    #[test]
    fn the_token_and_fallback_match_the_server() {
        use camerata_server::client_run_hold::{notice, HeldRun, HoldCause};
        assert_eq!(REFUSED, camerata_server::client_run_hold::REFUSED);
        let server = notice(HeldRun::PrResolve, HoldCause::ClientEngagement);
        assert_eq!(
            FALLBACK,
            server.replace("PR feedback resolution", "this run"),
            "the fallback is the server's sentence with the run unnamed"
        );
    }

    #[test]
    fn the_notice_renders_the_text_under_its_control() {
        fn harness() -> Element {
            rsx! { RunHoldNotice { notice: FALLBACK.to_string(), control: "resolve-pr".to_string() } }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("No model was called"), "{html}");
        assert!(html.contains("run-hold-notice:resolve-pr"), "{html}");
    }
}
