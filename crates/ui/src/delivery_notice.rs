//! The notice under a delivery control on a client engagement (#785).
//!
//! On a client engagement the server refuses every push, ship and pull request route until the
//! approval step is built (`camerata_server::client_delivery`). The controls stay visible and
//! enabled, so each one explains itself: a click sends the request, the server answers `409` with
//! `{ "refused": "client_delivery", "message": ... }`, and this notice appears directly under the
//! control that was clicked, with a link button to the Docs section on delivery. Nothing else is
//! sent, and the local commit, branch and worktree are untouched.
//!
//! The same controls show the other send refusal the server has (#1006): text that holds a key
//! value the secret search found (or text that cannot be checked because an inspection's key list
//! is missing) is refused with `{ "refused": "key_values", "message": ... }`, the seal sweep's own
//! sentence. That notice links to the Docs section on key values in what the app sends.

use dioxus::prelude::*;

use crate::cockpit::CockpitView;

pub(crate) mod key_value_offer;

/// The `refused` value the server puts in a delivery refusal (`client_delivery::REFUSED`).
pub(crate) const REFUSED: &str = "client_delivery";

/// The notice, word for word as the server sends it (`client_delivery::NOTICE`, the sentence of
/// #785). The notice shown is always the server's own `message`; this copy is the fallback for a
/// refusal whose body carries none, and a test pins it against the server's.
pub(crate) const NOTICE: &str = "Not sent. On a client engagement, delivery to the client's repository waits for the approval step, which is not built yet. Nothing left this machine.";

/// The `refused` value the server puts in a key-value send refusal (`key_values::SEND_REFUSED`,
/// #1006).
pub(crate) const KEY_VALUES_REFUSED: &str = "key_values";

/// The fallback for a key-value send refusal whose body carries no `message` (the server always
/// sends its own sentence, which names the place the value was found and never the value).
pub(crate) const KEY_VALUES_NOTICE: &str = "The text was not written: it holds a key value the secret search found, or it cannot be checked for one. Nothing was sent.";

/// What every key-value send refusal says, the seal sweep's own `"<what> was not written: "`. The
/// notice links to the key-value Docs section when it carries this, else to the delivery one.
pub(crate) const KEY_VALUES_MARK: &str = " was not written: ";

/// The `data-control` mark of each delivery control (and so of the notice under it), which the
/// click tests find by. Plain constants, so each mark is a dynamic attribute the tests can see.
pub(crate) const CTRL_PUSH: &str = "push";
pub(crate) const CTRL_SHIP: &str = "ship";
pub(crate) const CTRL_OPEN_PR: &str = "open-pr";
pub(crate) const CTRL_PUSH_BRANCH: &str = "push-branch";
pub(crate) const CTRL_OPEN_PR_STEP: &str = "open-pr-step";
pub(crate) const CTRL_SHIP_ALL: &str = "ship-all";
pub(crate) const CTRL_OPEN_GOV_PR: &str = "open-governance-pr";
pub(crate) const CTRL_PROCESS_TRIAGE: &str = "process-triage";
pub(crate) const CTRL_PR_COMMENT_TEXT: &str = "pr-comment-text";
pub(crate) const CTRL_POST_PR_COMMENT: &str = "post-pr-comment";
pub(crate) const CTRL_INVEST_COMMENT_TEXT: &str = "invest-comment-text";
pub(crate) const CTRL_INVEST_POST_COMMENT: &str = "invest-post-comment";
pub(crate) const CTRL_CI_STORY_MECHANICAL: &str = "ci-story-mechanical";
pub(crate) const CTRL_CI_STORY_ARCHITECTURAL: &str = "ci-story-architectural";
pub(crate) const CTRL_CI_STORY_VCS_METADATA: &str = "ci-story-vcs-metadata";
/// "Add rules to repo(s)" on the proposed rules table (#814).
pub(crate) const CTRL_APPLY_RULES: &str = "apply-rules";
/// "Emit rules locally" on the Rules screen, refused when Push or Open a PR is ticked (#814).
pub(crate) const CTRL_EMIT_LOCAL: &str = "emit-local";
/// The Intake work item comment (#814).
pub(crate) const CTRL_INTAKE_COMMENT_TEXT: &str = "intake-comment-text";
pub(crate) const CTRL_INTAKE_POST_COMMENT: &str = "intake-post-comment";
/// The Ship panel's "Comment link" on the story (#814).
pub(crate) const CTRL_COMMENT_LINK: &str = "comment-link";

/// Whether one repository's result in a per-repository answer (Apply, Open governance PR, Emit
/// rules locally) is a send refusal the notice shows: the server marks it with `refused`, the
/// delivery guard's (#814) or the key-value check's (#1006).
pub(crate) fn is_refused(refused: Option<&str>) -> bool {
    matches!(refused, Some(REFUSED | KEY_VALUES_REFUSED))
}

/// The fallback notice for a refusal of the kind `refused` whose body carries no message.
pub(crate) fn fallback_notice(refused: Option<&str>) -> &'static str {
    if refused == Some(KEY_VALUES_REFUSED) {
        KEY_VALUES_NOTICE
    } else {
        NOTICE
    }
}

/// The label of the link button.
pub(crate) const DOCS_LINK_LABEL: &str = "What the approval step will do";

/// The heading of the Docs section the link opens (in the User Guide).
pub(crate) const DOCS_SECTION_HEADING: &str = "Delivery to a client's repository";

/// The label of the link button under a key-value send refusal.
pub(crate) const KEY_VALUES_LINK_LABEL: &str = "Why it was not sent";

/// The heading of the Docs section on key values in what the app sends (in the User Guide).
pub(crate) const KEY_VALUES_SECTION_HEADING: &str = "Key values in what the app sends";

/// The Docs section the link asks for, read by the Docs view when it opens. `None` when no
/// section was asked for.
pub(crate) static DOCS_SECTION: GlobalSignal<Option<&'static str>> = Signal::global(|| None);

/// The notice for a server answer, or `None` when the answer is not a delivery refusal: the
/// refusal's own `message`, else [`NOTICE`] for a client delivery refusal and
/// [`KEY_VALUES_NOTICE`] for a key-value send refusal.
pub(crate) fn refusal_notice(body: &serde_json::Value) -> Option<String> {
    let fallback = match body.get("refused").and_then(|r| r.as_str()) {
        Some(REFUSED) => NOTICE,
        Some(KEY_VALUES_REFUSED) => KEY_VALUES_NOTICE,
        _ => return None,
    };
    Some(
        body.get("message")
            .and_then(|m| m.as_str())
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(fallback)
            .to_string(),
    )
}

/// The link button under a notice: its label and the Docs section it opens. A key-value send
/// refusal opens the key-value section; every other notice the delivery one.
pub(crate) fn docs_link_for(notice: &str) -> (&'static str, &'static str) {
    if notice.contains(KEY_VALUES_MARK) {
        (KEY_VALUES_LINK_LABEL, KEY_VALUES_SECTION_HEADING)
    } else {
        (DOCS_LINK_LABEL, DOCS_SECTION_HEADING)
    }
}

/// What a write to the client's side came to: done with a value, refused by the delivery guard
/// (with the notice to show) or failed for any other reason. The three are told apart so a
/// refusal shows the owner's sentence, never a hint about a token.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Delivery<T> {
    Done(T),
    Refused(String),
    Failed,
}

impl<T> Delivery<T> {
    /// The value when it was done, `None` for a refusal and for a failure.
    #[cfg(test)]
    pub(crate) fn done(self) -> Option<T> {
        match self {
            Delivery::Done(v) => Some(v),
            _ => None,
        }
    }

    /// Read a server answer: a delivery refusal first, else `ok` reads the value.
    pub(crate) fn from_answer(
        body: &serde_json::Value,
        ok: impl FnOnce(&serde_json::Value) -> Option<T>,
    ) -> Self {
        if let Some(notice) = refusal_notice(body) {
            return Delivery::Refused(notice);
        }
        match ok(body) {
            Some(v) => Delivery::Done(v),
            None => Delivery::Failed,
        }
    }
}

/// Ask for the Docs section under `heading` (the delivery one or the key-value one) and go to the
/// Docs view (when there is a cockpit to go in: tests mount a screen alone).
pub(crate) fn open_docs_section(nav: Option<Signal<CockpitView>>, heading: &'static str) {
    *DOCS_SECTION.write() = Some(heading);
    if let Some(mut view) = nav {
        view.set(CockpitView::Docs);
    }
}

/// The notice and its link button. `control` names the control it sits under (`data-control` on
/// both elements, so a test finds the one under the control it clicked).
#[component]
pub(crate) fn DeliveryNotice(notice: String, control: String) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    let (label, heading) = docs_link_for(&notice);
    rsx! {
        div {
            class: "delivery-notice",
            role: "status",
            "data-control": "delivery-notice:{control}",
            p { class: "delivery-notice-text", "{notice}" }
            if notice.contains(key_value_offer::NEEDS_CHECK_MARK) {
                key_value_offer::KeyValueSendCheck {}
            }
            button {
                class: "btn-secondary delivery-notice-link",
                "data-control": "delivery-docs-link:{control}",
                onclick: move |_| open_docs_section(nav, heading),
                "{label}"
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod click_support;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delivery_refusal_yields_the_servers_message() {
        let body = serde_json::json!({ "ok": false, "refused": "client_delivery", "message": "Not sent. Words." });
        assert_eq!(refusal_notice(&body).as_deref(), Some("Not sent. Words."));
    }

    #[test]
    fn a_refusal_without_a_message_falls_back_to_the_owners_sentence() {
        let body = serde_json::json!({ "refused": "client_delivery" });
        assert_eq!(refusal_notice(&body).as_deref(), Some(NOTICE));
    }

    #[test]
    fn any_other_answer_is_not_a_delivery_refusal() {
        for body in [
            serde_json::json!({ "ok": false, "message": "no token" }),
            serde_json::json!({ "error": "this UoW has no branch yet" }),
            serde_json::json!({ "refused": "something_else" }),
            serde_json::json!(null),
        ] {
            assert_eq!(refusal_notice(&body), None, "{body}");
        }
    }

    #[test]
    fn the_notice_is_the_owners_sentence_word_for_word() {
        assert_eq!(
            NOTICE,
            "Not sent. On a client engagement, delivery to the client's repository waits for the approval step, which is not built yet. Nothing left this machine."
        );
        // The server's copy and this one are the same sentence.
        assert_eq!(NOTICE, camerata_server::client_delivery::NOTICE);
        assert_eq!(REFUSED, camerata_server::client_delivery::REFUSED);
    }

    /// The docs say what the code does: the User Guide has the section the link opens, with the
    /// notice and the closed-until-approval claim, and DATA_HANDLING says client delivery is
    /// closed until the approval step.
    #[test]
    fn the_docs_carry_the_delivery_section_and_the_claim() {
        let guide = include_str!("../../../docs/USER_GUIDE.md");
        assert!(
            guide.contains(&format!("\n## {DOCS_SECTION_HEADING}\n")),
            "the User Guide has the section the link button opens"
        );
        let section = guide
            .split(&format!("\n## {DOCS_SECTION_HEADING}\n"))
            .nth(1)
            .and_then(|rest| rest.split("\n## ").next())
            .expect("the section")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let section = section.as_str();
        assert!(
            section.contains("delivery is closed on a client engagement"),
            "{section}"
        );
        assert!(section.contains(NOTICE), "{section}");
        assert!(section.contains(DOCS_LINK_LABEL), "{section}");
        let data = include_str!("../../../DATA_HANDLING.md");
        assert!(
            data.contains("on a client engagement delivery is closed"),
            "DATA_HANDLING"
        );
        assert!(data.contains(NOTICE), "DATA_HANDLING");
    }

    /// #1006: the server's key-value send refusal reads as a notice too, the server's own
    /// sentence, so every delivery control shows it instead of a failure to send.
    #[test]
    fn a_key_value_send_refusal_yields_the_servers_sentence() {
        let sentence = "The comment was not written: (line 1) holds the private key the secret search found at acme/chain-donations: src/signer.ts:1; no file may ship a key value the search found (value-aware seal sweep)";
        let body = serde_json::json!({
            "ok": false, "refused": "key_values", "gate": "key_values",
            "message": sentence, "error": sentence, "problems": [],
        });
        assert_eq!(refusal_notice(&body).as_deref(), Some(sentence));
        let bare = serde_json::json!({ "refused": "key_values" });
        assert_eq!(refusal_notice(&bare).as_deref(), Some(KEY_VALUES_NOTICE));
        assert_eq!(
            KEY_VALUES_REFUSED,
            camerata_server::key_values::SEND_REFUSED
        );
    }

    /// The link under a key-value refusal opens the key-value section; the delivery notice keeps
    /// its own link. The server's sentence always carries the mark the choice reads.
    #[test]
    fn the_link_follows_the_refusal() {
        assert_eq!(
            docs_link_for(NOTICE),
            (DOCS_LINK_LABEL, DOCS_SECTION_HEADING)
        );
        assert_eq!(
            docs_link_for(KEY_VALUES_NOTICE),
            (KEY_VALUES_LINK_LABEL, KEY_VALUES_SECTION_HEADING)
        );
        let refusal = camerata_server::key_values::KeyValueRefusal {
            file: "The issue".to_string(),
            problems: vec![("(line 1)".to_string(), "holds a key".to_string())],
        };
        assert!(refusal.to_string().contains(KEY_VALUES_MARK));
        assert_eq!(
            docs_link_for(&refusal.to_string()),
            (KEY_VALUES_LINK_LABEL, KEY_VALUES_SECTION_HEADING)
        );
    }

    /// The User Guide has the section the key-value link opens, and it says what the code does.
    #[test]
    fn the_docs_carry_the_key_value_section() {
        let guide = include_str!("../../../docs/USER_GUIDE.md");
        let heading = format!("\n## {KEY_VALUES_SECTION_HEADING}\n");
        assert!(guide.contains(&heading), "the User Guide has the section");
        let section = guide
            .split(&heading)
            .nth(1)
            .and_then(|rest| rest.split("\n## ").next())
            .expect("the section")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(section.contains("value-aware seal sweep"), "{section}");
        assert!(section.contains("nothing is sent"), "{section}");
        assert!(section.contains(KEY_VALUES_LINK_LABEL), "{section}");
    }

    #[test]
    fn a_key_value_notice_renders_its_own_link_button() {
        fn harness() -> Element {
            rsx! { DeliveryNotice { notice: KEY_VALUES_NOTICE.to_string(), control: "open-pr".to_string() } }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains(KEY_VALUES_LINK_LABEL), "{html}");
        assert!(!html.contains(DOCS_LINK_LABEL), "{html}");
    }

    #[test]
    fn the_notice_renders_the_text_and_the_link_button() {
        fn harness() -> Element {
            rsx! { DeliveryNotice { notice: NOTICE.to_string(), control: "push".to_string() } }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Nothing left this machine."), "{html}");
        assert!(html.contains(DOCS_LINK_LABEL), "{html}");
        assert!(html.contains("delivery-notice:push"), "{html}");
    }
}
