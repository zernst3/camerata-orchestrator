//! The "Reinstall <tool>" button (#1115): the way out of a changed-install refusal (#709), shown
//! wherever the refusal sentence is. The places are the failure banner of an inspection that did
//! not start, the failed tools part of a run, the coverage note of a tool that was not run (the
//! dependency audit's osv-scanner among them) and a refused PDF export.
//!
//! The button reads the tool from the refusal itself
//! ([`camerata_api_types::tool_reinstall::refused_tool`]), so it shows only beside that sentence
//! and never beside any other failure. A click asks the server to reinstall the tool
//! (`POST /api/tools/:tool/reinstall`): the changed folder is moved aside under `changed/`, never
//! deleted, and the pinned version is installed fresh. The button then shows the server's
//! sentence ("<tool> was installed again. The changed copy is kept at ...; you may delete it."),
//! or its refusal (offline, nothing is touched). Nothing else reinstalls a tool.

use super::*;
use camerata_api_types::tool_reinstall::{button_label, refused_tool, route_for, ReinstallAnswer};

/// The `data-control` mark of every "Reinstall <tool>" button.
pub(in crate::cockpit) const CTRL_REINSTALL_TOOL: &str = "reinstall-tool";

/// Ask the server to reinstall `tool`: its sentence, or its refusal sentence.
pub(in crate::cockpit) async fn reinstall_tool_call(
    folder: &AppFolder,
    tool: &str,
) -> Result<String, String> {
    let resp = sent(
        folder,
        reqwest::Client::new().post(format!("{}{}", crate::bff_base(), route_for(tool))),
    )
    .await
    .map_err(|e| format!("could not reach the app's server: {e}"))?;
    if !resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        return Err(body["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{tool} could not be installed again.")));
    }
    resp.json::<ReinstallAnswer>()
        .await
        .map(|a| a.sentence)
        .map_err(|e| format!("the reinstall's answer could not be read: {e}"))
}

/// The button for the refusal in `text`, or nothing when `text` holds no changed-install refusal.
/// `id` is the element's id, so each place keeps its own.
#[component]
pub(in crate::cockpit) fn ReinstallToolButton(id: String, text: String) -> Element {
    let app_folder = use_app_folder_copy();
    let mut busy = use_signal(|| false);
    // The server's sentence once the reinstall finished, or its refusal.
    let mut outcome = use_signal(|| Option::<Result<String, String>>::None);
    let Some(tool) = refused_tool(&text) else {
        return rsx! {};
    };
    let label = button_label(tool);
    rsx! {
        div { id: "{id}", class: "reinstall-tool",
            button {
                id: "{id}-button",
                class: "btn-secondary",
                r#type: "button",
                "data-control": CTRL_REINSTALL_TOOL,
                disabled: busy(),
                title: "Move the changed install aside under changed/ in the tooling folder, never deleting it, and install the pinned version again.",
                onclick: move |_| {
                    if busy() {
                        return;
                    }
                    busy.set(true);
                    spawn(async move {
                        let _guard = crate::loading::LoadingGuard::new();
                        outcome.set(Some(reinstall_tool_call(&app_folder(), tool).await));
                        busy.set(false);
                    });
                },
                if busy() { "Reinstalling {tool}\u{2026}" } else { "{label}" }
            }
            match outcome() {
                Some(Ok(sentence)) => rsx! {
                    p { class: "reinstall-tool-done", role: "status", "{sentence}" }
                },
                Some(Err(refusal)) => rsx! {
                    p { class: "reinstall-tool-refused", role: "alert", "{refusal}" }
                },
                None => rsx! {},
            }
        }
    }
}
