//! The detected stack list on the inspection setup: one row per repo with its languages and
//! frameworks, and for a repo that builds on a model API the **AI app** chip with the "Found in"
//! line under it naming the evidence (#370, #723). The words come from
//! `camerata_ui_core::scan::ai_app`.

use super::*;
use camerata_ui_core::scan::ai_app::{found_in_line, frameworks_without_ai_app, AI_APP};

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
                    tech.extend(frameworks_without_ai_app(&s.frameworks));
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
                                        title: "This repo uses an AI library or calls a model API, so the ai-app rules apply to it.",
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
