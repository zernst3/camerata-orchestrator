//! One saved inspection, open: its findings in the review lanes and the export panel that builds
//! its package again (#1189).
//!
//! [`OpenedInspection`] is self-contained. The review lanes and the export panel read contexts the
//! results screen normally provides (the code viewer, the stacked group view, the palette, the
//! door to a held row, the counter that re-reads the shell, the held-rows filter, the open
//! inspection); this component provides them itself, so it works wherever the screen is mounted.
//! Anything the app already provides above it (the toast stack, the loading counter) it uses
//! rather than replaces.
//!
//! An earlier inspection is read only: the lanes say so and every write is refused by the server
//! (#790). The latest inspection opened here is the one the review shows by default, so it is not
//! read only, and the header says "latest".

use std::collections::HashMap;

use camerata_ui_core::inspection_history::HistoryRow;
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::viewer::ViewerCache;
use dioxus::prelude::*;

use crate::cockpit::palette::{PaletteRoot, PaletteSlot};
use crate::cockpit::review_shell::{OpenInspection, ReviewShellHost};
use crate::cockpit::scan::{AuditReportExportPanel, RuleHubRequest};
use crate::cockpit::stack::{StackRoot, StackSlot};
use crate::cockpit::tree::{DoorRequest, ShellRefresh};
use crate::cockpit::viewer::{ViewerHubOpen, ViewerRoot, ViewerSlot};
use crate::toast::Toast;

/// What the flat-view lane shows here: the Queue belongs to the results screen of a new
/// inspection, not to this one.
const FLAT_VIEW_NOTE: &str =
    "The flat view is the Queue of a new inspection. This screen shows the review lanes of a saved inspection.";

/// One saved inspection, open. `on_back` returns to the list.
#[component]
pub(super) fn OpenedInspection(
    project_id: String,
    row: HistoryRow,
    on_back: EventHandler<()>,
) -> Element {
    // The inspection the lanes and the export panel show: this row's, until the operator picks
    // **Open latest** in the lanes' banner, which clears it.
    let opened = use_signal({
        let id = row.id.clone();
        move || Some(id.clone())
    });
    use_context_provider(|| OpenInspection(opened));

    // The toast stack: the app's own when it provides one (so its host shows the messages), else
    // this component's, shown below.
    let toasts_above = try_use_context::<Signal<Vec<Toast>>>();
    let own_toasts = use_signal(Vec::<Toast>::new);
    let toasts = toasts_above.unwrap_or(own_toasts);
    if toasts_above.is_none() {
        use_context_provider(|| toasts);
    }

    use_context_provider(|| Signal::new(ViewerCache::new()));
    use_context_provider(|| ViewerSlot(Signal::new(None)));
    use_context_provider(|| StackSlot(Signal::new(None)));
    use_context_provider(|| PaletteSlot(Signal::new(None)));
    let hub_open = use_signal(|| Option::<RuleHubRequest>::None);
    use_context_provider(|| ViewerHubOpen(hub_open));
    let door = use_signal(|| Option::<Door>::None);
    use_context_provider(|| DoorRequest(door));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    use_context_provider(crate::cockpit::export_gate::HeldRows::new);
    // The export panel posts the stored decisions, not a screen's draft: it starts with none.
    let dispositions = use_signal(HashMap::new);

    let title = row.opened_title();
    // **Open latest** in the lanes' banner clears the open inspection: the header then says latest.
    let kind = if !row.latest && opened.read().is_some() {
        "earlier"
    } else {
        "latest"
    };
    rsx! {
        div { class: "history-opened", "data-opened-inspection": "{row.id}",
            div { class: "history-opened-bar",
                button {
                    class: "btn-edit-sm history-back",
                    onclick: move |_| on_back.call(()),
                    "Back to saved inspections"
                }
                h3 { class: "history-opened-title", "{title}" }
                span { class: "history-opened-kind", "data-kind": "{kind}",
                    if kind == "earlier" { "Earlier inspection, read only" } else { "Latest inspection" }
                }
            }
            ReviewShellHost { project_id: project_id.clone(),
                div { class: "pane-empty", "{FLAT_VIEW_NOTE}" }
            }
            // The export panel acts on the inspection the lanes show: drawn afresh when **Open
            // latest** changes it, so its gate and its export never hold the other one's.
            for shown in std::iter::once(opened.read().clone()) {
                AuditReportExportPanel {
                    key: "{shown.as_deref().unwrap_or(\"latest\")}",
                    project_id: project_id.clone(),
                    dispositions,
                }
            }
        }
        StackRoot {}
        PaletteRoot {}
        ViewerRoot {}
        if toasts_above.is_none() {
            crate::toast::ToastHost {}
        }
    }
}
