//! The key-value check offered by an export refusal (#1005).
//!
//! Every export of an inspection saved before #924 is refused: the inspection kept no record of
//! the key values its secret search found, so nothing can be checked against them. The server's
//! refusal carries `key_value_check` beside its sentence ([`super::ExportRefusal`]); the panel
//! that tried the export then shows the sentence with the action, and the action posts the
//! check's route the refusal gave (`POST /api/projects/:id/key-value-check`, with the inspection
//! for an earlier one), which makes the record with no model call. Once it
//! answers, the refusal goes and the operator exports again. A check the server refuses keeps the
//! export's refusal on screen and says why (the repository and the problem).

use super::exports::CheckOffer;
use super::*;
use crate::delivery_notice::key_value_offer::post_check;

/// The `data-control` mark of the action's button (the click tests find it by it).
pub(in crate::cockpit) const KEY_VALUE_CHECK_MARK: &str = "key-value-check";

/// The action's words, the same as the server's (`backfill::ACTION_LABEL`).
pub(in crate::cockpit) const KEY_VALUE_CHECK_LABEL: &str = "Check this inspection for key values";

/// The refusal of an export whose inspection has no key-value record, with the action that makes
/// one. Draws nothing while `refusal` is `None`; the panel sets it from a refusal that offers the
/// check and clears it when an export passes.
#[component]
pub(in crate::cockpit) fn KeyValueCheckOffer(refusal: Signal<Option<CheckOffer>>) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut refusal = refusal;
    let mut checking = use_signal(|| false);
    let mut failed: Signal<Option<String>> = use_signal(|| None);
    let Some(CheckOffer { message, route }) = refusal.read().clone() else {
        return rsx! {};
    };
    rsx! {
        div { class: "key-value-check export-blocked", role: "alert",
            p { class: "key-value-check-refusal export-blocked-head", "{message}" }
            button {
                class: "btn-edit-sm key-value-check-run",
                "data-control": KEY_VALUE_CHECK_MARK,
                disabled: checking(),
                onclick: move |_| {
                    let route = route.clone();
                    checking.set(true);
                    spawn(async move {
                        let _guard = crate::loading::LoadingGuard::new();
                        match post_check(&route).await {
                            Ok(done) => {
                                failed.set(None);
                                refusal.set(None);
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, done);
                            }
                            Err(why) => failed.set(Some(why)),
                        }
                        checking.set(false);
                    });
                },
                if checking() { "Checking\u{2026}" } else { "{KEY_VALUE_CHECK_LABEL}" }
            }
            if let Some(why) = failed.read().clone() {
                p { class: "key-value-check-failed", "{why}" }
            }
        }
    }
}
