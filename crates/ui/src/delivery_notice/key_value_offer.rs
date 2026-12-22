//! The check offered under a refused send (#1006, #1005). A send is refused while any saved
//! inspection has no key list, earlier ones included, so the offer covers them all with one press:
//! the server lists them (`GET /api/key-value-checks`), and the button posts each one's check.
//! None of it calls a model. When every check answers, the operator sends again.

use dioxus::prelude::*;

/// The words every refusal for a missing key list carries (`key_values::KEY_VALUE_CHECK_WAY_OUT`
/// on the server, which a test pins): a refusal for a value found in the text does not.
pub(crate) const NEEDS_CHECK_MARK: &str = "needs the key-value check first";

/// The `data-control` mark of the button.
pub(crate) const CHECK_ALL_MARK: &str = "key-value-check-all";

/// What is said once every listed inspection has its key list.
pub(crate) const ALL_CHECKED: &str = "Every inspection listed has been checked. Send again.";

/// One inspection the server lists: what to call it and its check's route.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
struct Unchecked {
    name: String,
    route: String,
}

/// The button's words for `count` inspections.
fn label_for(count: usize) -> String {
    if count == 1 {
        "Check this inspection for key values".to_string()
    } else {
        format!("Check these {count} inspections for key values")
    }
}

/// Post the check at `route` (the server's): its sentence on success, its refusal's otherwise.
pub(crate) async fn post_check(route: &str) -> Result<String, String> {
    let resp = reqwest::Client::new()
        .post(format!("{}{route}", crate::bff_base()))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let ok = resp.status().is_success();
    let message = resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(String::from));
    if ok {
        Ok(message.unwrap_or_else(|| "This inspection was checked for key values.".to_string()))
    } else {
        Err(message.unwrap_or_else(|| "The key-value check could not run.".to_string()))
    }
}

/// The inspections with no key list, as the server has them now. Empty when it cannot be asked.
async fn unchecked() -> Vec<Unchecked> {
    let asked = reqwest::get(format!("{}/api/key-value-checks", crate::bff_base())).await;
    let Ok(resp) = asked else {
        return Vec::new();
    };
    resp.json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|mut v| serde_json::from_value(v["inspections"].take()).ok())
        .unwrap_or_default()
}

/// The offer under a message line that is not a [`super::DeliveryNotice`] (a CI rules story, a
/// design or a story published): drawn only when `text` is a refusal for a missing key list.
#[component]
pub(crate) fn KeyValueSendOffer(text: String) -> Element {
    rsx! {
        if text.contains(NEEDS_CHECK_MARK) {
            KeyValueSendCheck {}
        }
    }
}

/// What the offer holds when no server is asked: the review gallery provides one to draw each
/// state.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct OfferPicture {
    pub inspections: Vec<String>,
    pub refused: Vec<String>,
    pub checking: bool,
    pub all_checked: bool,
}

/// The list and the one button. Draws nothing until the server names an inspection to check.
#[component]
pub(super) fn KeyValueSendCheck() -> Element {
    let picture = use_hook(try_consume_context::<OfferPicture>);
    let ask = picture.is_none();
    let drawn = use_hook(|| picture.unwrap_or_default());
    let mut pending: Signal<Vec<Unchecked>> = use_signal(|| {
        let named = drawn.inspections.iter().map(|name| Unchecked {
            name: name.clone(),
            route: String::new(),
        });
        named.collect()
    });
    let mut failures: Signal<Vec<String>> = use_signal(|| drawn.refused.clone());
    let mut checking = use_signal(|| drawn.checking);
    let mut all_checked = use_signal(|| drawn.all_checked);
    use_future(move || async move {
        if ask {
            pending.set(unchecked().await);
        }
    });

    let waiting = pending.read().clone();
    if waiting.is_empty() {
        return rsx! {
            if all_checked() {
                p { class: "key-value-check-done", role: "status", "{ALL_CHECKED}" }
            }
        };
    }
    let label = label_for(waiting.len());
    rsx! {
        div { class: "key-value-check",
            ul { class: "key-value-check-list",
                for item in waiting.iter() {
                    li { "{item.name}" }
                }
            }
            button {
                class: "btn-edit-sm key-value-check-run",
                "data-control": CHECK_ALL_MARK,
                disabled: checking(),
                onclick: move |_| {
                    let items = pending.read().clone();
                    checking.set(true);
                    spawn(async move {
                        let _guard = crate::loading::LoadingGuard::new();
                        let mut refused = Vec::new();
                        for item in &items {
                            if let Err(why) = post_check(&item.route).await {
                                refused.push(format!("{}: {why}", item.name));
                            }
                        }
                        let left = unchecked().await;
                        all_checked.set(left.is_empty() && refused.is_empty());
                        failures.set(refused);
                        pending.set(left);
                        checking.set(false);
                    });
                },
                if checking() { "Checking\u{2026}" } else { "{label}" }
            }
            for why in failures.read().iter() {
                p { class: "key-value-check-failed", "{why}" }
            }
        }
    }
}

#[cfg(test)]
#[path = "key_value_offer_tests.rs"]
mod tests;
