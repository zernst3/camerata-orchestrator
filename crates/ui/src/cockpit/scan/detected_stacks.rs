//! The detected stack list on the inspection setup: one row per repo with its languages and
//! frameworks; for a repo that builds on a model API, the **AI app** chip with the "Found in"
//! line under it naming the evidence (#370, #723). The words come from
//! `camerata_ui_core::scan::ai_app`.

use super::*;
use camerata_ui_core::scan::ai_app::{
    found_in_line, frameworks_without_ai_app, AI_APP, AI_APP_TITLE,
};

/// The detected stack list, one row per repo. Renders nothing when no stack was detected.
#[component]
pub(crate) fn DetectedStacks(stacks: Vec<StackView>) -> Element {
    if stacks.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "scan-stacks",
            for s in stacks.iter() {
                {
                    let ai_app = s.frameworks.iter().any(|f| f == AI_APP);
                    let mut tech = s.languages.clone();
                    // A blockchain client is named with its libraries (#856 story 1).
                    tech.extend(frameworks_without_ai_app(&s.frameworks).into_iter().map(|f| {
                        camerata_ui_core::scan::chain_stack::framework_display(
                            &f,
                            &s.chain_libraries,
                        )
                    }));
                    let tech = if tech.is_empty() && !ai_app {
                        "stack not detected".to_string()
                    } else {
                        tech.join(" · ")
                    };
                    let found_in = if ai_app { found_in_line(&s.ai_signals) } else { None };
                    rsx! {
                        div { class: "scan-stack-entry", key: "{s.repo}",
                            div { class: "scan-stack",
                                span { class: "scan-stack-repo", "{s.repo}" }
                                span { class: "scan-stack-tech", "{tech}" }
                                if ai_app {
                                    span {
                                        class: "scan-stack-chip scan-stack-ai",
                                        title: AI_APP_TITLE,
                                        "{AI_APP}"
                                    }
                                }
                            }
                            if let Some(line) = found_in {
                                p { class: "scan-stack-found", "{line}" }
                            }
                        }
                    }
                }
            }
        }
    }
}
