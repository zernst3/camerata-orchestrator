use super::*;

/// The `data-control` marks of the Emit cascade toggles, which the click tests tick by.
pub(in crate::cockpit) const CTRL_EMIT_BRANCH: &str = "emit-branch";
pub(in crate::cockpit) const CTRL_EMIT_PUSH: &str = "emit-push";
pub(in crate::cockpit) const CTRL_EMIT_PR: &str = "emit-pr";

/// "Emit rules locally" on the Rules screen: write the project's ruleset (base selections and
/// custom rules) into each repo's LOCAL working copy. Rules only ever emit locally; the cascade
/// toggles beside it escalate from there, each requiring the previous: commit onto a managed
/// branch, push it, open a PR.
///
/// On a client engagement a push or a pull request is refused (#785). The button stays enabled,
/// and a refused click shows the delivery notice directly under it, with the link to the Docs
/// section on delivery (#814). Writing locally with neither ticked sends nothing and still works.
#[component]
pub(in crate::cockpit) fn EmitControl(project_id: String) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut emitting = use_signal(|| false);
    // Emitting writes into (and would re-clone) every repo's checkout, so it is off while any
    // repo's folder is not linked or its source was deleted on purpose; the notice beside it carries the way back.
    let source_block = crate::source_ui::use_scan_block();
    let mut emit_branch = use_signal(|| false);
    let mut emit_push = use_signal(|| false);
    let mut emit_pr = use_signal(|| false);
    // The delivery notice under the button, cleared when it is clicked again.
    let mut notice = use_signal(|| Option::<String>::None);
    rsx! {
        div { class: "rules-emit",
            div { class: "delivery-control",
                button {
                    class: "btn-run",
                    "data-control": crate::delivery_notice::CTRL_EMIT_LOCAL,
                    disabled: emitting() || source_block.is_some(),
                    onclick: move |_| {
                        let id = project_id.clone();
                        let (b, pu, pr) = (emit_branch(), emit_push(), emit_pr());
                        emitting.set(true);
                        notice.set(None);
                        spawn(async move {
                            let answer = emit_project_local(&app_folder(), &id, b, pu, pr).await;
                            if let Some(n) = answer.notice {
                                notice.set(Some(n));
                            }
                            if let Some((ok, line)) = answer.summary {
                                crate::toast::push_toast(
                                    toasts,
                                    if ok { crate::toast::ToastKind::Info } else { crate::toast::ToastKind::Error },
                                    line,
                                );
                            }
                            emitting.set(false);
                        });
                    },
                    if emitting() { "Emitting…" } else { "Emit rules locally" }
                }
                if let Some(notice) = notice() {
                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_EMIT_LOCAL.to_string() }
                }
            }
            if let Some(block) = source_block.clone() {
                crate::source_ui::ScanBlockNotice { block }
            }
            // Cascading toggles. Unchecking a level clears the deeper ones so a request can never
            // be branch=false but push=true.
            label { class: "emit-toggle",
                input {
                    r#type: "checkbox",
                    "data-control": CTRL_EMIT_BRANCH,
                    checked: emit_branch(),
                    onchange: move |e| {
                        let on = e.checked();
                        emit_branch.set(on);
                        if !on { emit_push.set(false); emit_pr.set(false); }
                    },
                }
                "Save emits on a new branch"
            }
            label { class: if emit_branch() { "emit-toggle" } else { "emit-toggle disabled" },
                input {
                    r#type: "checkbox",
                    "data-control": CTRL_EMIT_PUSH,
                    checked: emit_push(),
                    disabled: !emit_branch(),
                    onchange: move |e| {
                        let on = e.checked();
                        emit_push.set(on);
                        if !on { emit_pr.set(false); }
                    },
                }
                "Push to GitHub"
            }
            label { class: if emit_push() { "emit-toggle" } else { "emit-toggle disabled" },
                input {
                    r#type: "checkbox",
                    "data-control": CTRL_EMIT_PR,
                    checked: emit_pr(),
                    disabled: !emit_push(),
                    onchange: move |e| emit_pr.set(e.checked()),
                }
                "Open a PR"
            }
            span { class: "rules-emit-hint", "Rebuilds each repo's AGENTS.md / CONVENTIONS.md / gate config from this project's ruleset into the local checkout. Custom rules are always carried through. Push and Open-a-PR require a connected GitHub token." }
        }
    }
}
