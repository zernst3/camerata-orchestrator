//! The notice under a delivery control on a client engagement (#785).
//!
//! On a client engagement the server refuses every push, ship and pull request route until the
//! approval step is built (`camerata_server::client_delivery`). The controls stay visible and
//! enabled, so each one explains itself: a click sends the request, the server answers `409` with
//! `{ "refused": "client_delivery", "message": ... }`, and this notice appears directly under the
//! control that was clicked, with a link button to the Docs section on delivery. Nothing else is
//! sent, and the local commit, branch and worktree are untouched.

use crate::cockpit::long_text::RuleWords;
use dioxus::prelude::*;

use crate::cockpit::CockpitView;

/// The `refused` value the server puts in a delivery refusal (`client_delivery::REFUSED`).
pub(crate) const REFUSED: &str = "client_delivery";

/// The notice, word for word as the server sends it (`client_delivery::NOTICE`, the sentence of
/// #785). The notice shown is always the server's own `message`; this copy is the fallback for a
/// refusal whose body carries none, and a test pins it against the server's.
pub(crate) const NOTICE: &str = "Not sent. On a client engagement, delivery to the client's repository waits for the approval step, which is not built yet. Nothing left this machine.";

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
/// "Assign to me" in the Governed Development header (#1282).
pub(crate) const CTRL_ASSIGN: &str = "assign-me";
/// "Set parent" in the work item detail on Issue Management (#1097).
pub(crate) const CTRL_SET_PARENT: &str = "set-parent";
/// The parent issue number box beside "Set parent" (#1097).
pub(crate) const CTRL_SET_PARENT_INPUT: &str = "set-parent-input";
/// "Create App" on the Projects home (#1097).
pub(crate) const CTRL_CREATE_APP: &str = "create-app";
/// "Push to board & link" on the story-authoring panel: publishes a unit of work (#1097).
pub(crate) const CTRL_PUBLISH_UNIT: &str = "publish-unit";
/// "Publish all" on a design node's panel: publishes the design tree (#1097).
pub(crate) const CTRL_PUBLISH_DESIGN: &str = "publish-design";

/// Whether one repository's result in a per-repository answer (Apply, Open governance PR, Emit
/// rules locally) is a delivery refusal: the server marks it with `refused` (#814).
pub(crate) fn is_refused(refused: Option<&str>) -> bool {
    refused == Some(REFUSED)
}

/// The label of the link button.
pub(crate) const DOCS_LINK_LABEL: &str = "What the approval step will do";

/// The heading of the Docs section the link opens (in the User Guide).
pub(crate) const DOCS_SECTION_HEADING: &str = "Delivery to a client's repository";

/// The Docs section the link asks for, read by the Docs view when it opens. `None` when no
/// section was asked for.
pub(crate) static DOCS_SECTION: GlobalSignal<Option<&'static str>> = Signal::global(|| None);

/// The notice for a server answer, or `None` when the answer is not a delivery refusal: the
/// refusal's own `message`, else [`NOTICE`].
pub(crate) fn refusal_notice(body: &serde_json::Value) -> Option<String> {
    if body.get("refused").and_then(|r| r.as_str()) != Some(REFUSED) {
        return None;
    }
    Some(
        body.get("message")
            .and_then(|m| m.as_str())
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(NOTICE)
            .to_string(),
    )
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

/// Ask for the Docs section on delivery and go to the Docs view (when there is a cockpit to go
/// in: tests mount a screen alone).
pub(crate) fn open_delivery_docs(nav: Option<Signal<CockpitView>>) {
    *DOCS_SECTION.write() = Some(DOCS_SECTION_HEADING);
    if let Some(mut view) = nav {
        view.set(CockpitView::Docs);
    }
}

/// The notice and its link button. `control` names the control it sits under (`data-control` on
/// both elements, so a test finds the one under the control it clicked). `on_link` runs on a
/// press of the link, for a screen outside the cockpit that has its own way to the Docs.
#[component]
pub(crate) fn DeliveryNotice(
    notice: String,
    control: String,
    on_link: Option<EventHandler<()>>,
) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    rsx! {
        div {
            class: "delivery-notice",
            role: "status",
            "data-control": "delivery-notice:{control}",
            p { class: "delivery-notice-text", RuleWords { text: notice } }
            button {
                class: "btn-secondary delivery-notice-link",
                "data-control": "delivery-docs-link:{control}",
                onclick: move |_| {
                    open_delivery_docs(nav);
                    if let Some(on_link) = on_link {
                        on_link.call(());
                    }
                },
                "{DOCS_LINK_LABEL}"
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
