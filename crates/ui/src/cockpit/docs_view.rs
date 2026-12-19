//! The in-app documentation viewer.

use super::*;

/// In-app documentation viewer. Renders USER_GUIDE.md and TECHNICAL.md as
/// markdown, with a toggle to switch between them. Uses the same `md_to_html`
/// renderer and `.chat-turn-text.md` CSS that the chat bubble uses, so tables,
/// code blocks, and headings are styled consistently.
const DOCS_USER_GUIDE: &str = include_str!("../../../../docs/USER_GUIDE.md");

const DOCS_TECHNICAL: &str = include_str!("../../../../docs/TECHNICAL.md");

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocsTab {
    UserGuide,
    Technical,
}

#[component]
pub(super) fn DocsView() -> Element {
    let mut tab = use_signal(|| DocsTab::UserGuide);

    // A link button elsewhere (the delivery notice, #785) asks for a section: show the User Guide
    // and scroll to the heading, once.
    use_effect(move || {
        if let Some(heading) = *crate::delivery_notice::DOCS_SECTION.read() {
            tab.set(DocsTab::UserGuide);
            let js = format!(
                "setTimeout(function() {{ var hs = document.querySelectorAll('.docs-body h1, .docs-body h2, .docs-body h3'); \
                 for (var i = 0; i < hs.length; i++) {{ if (hs[i].textContent.trim().indexOf({heading:?}) === 0) {{ hs[i].scrollIntoView(); break; }} }} }}, 50);"
            );
            let _ = dioxus::document::eval(&js);
            *crate::delivery_notice::DOCS_SECTION.write() = None;
        }
    });

    let content = match tab() {
        DocsTab::UserGuide => crate::md::md_to_html(DOCS_USER_GUIDE),
        DocsTab::Technical => crate::md::md_to_html(DOCS_TECHNICAL),
    };

    rsx! {
        div { class: "docs-view",
            div { class: "chat-mode-toggle",
                button {
                    class: if tab() == DocsTab::UserGuide { "chat-mode-btn active" } else { "chat-mode-btn" },
                    onclick: move |_| tab.set(DocsTab::UserGuide),
                    "User Guide"
                }
                button {
                    class: if tab() == DocsTab::Technical { "chat-mode-btn active" } else { "chat-mode-btn" },
                    onclick: move |_| tab.set(DocsTab::Technical),
                    "Technical"
                }
            }
            div { class: "docs-body chat-turn-text md", dangerous_inner_html: content }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DOCS_USER_GUIDE;

    /// #1121: the guide names the current inspection controls and none of the retired checkboxes.
    #[test]
    fn the_guide_names_current_inspection_controls_and_no_retired_checkbox() {
        for retired in [
            "What to scan",
            "AI architectural review",
            "Deterministic scans",
            "Full scan",
            "Re-scan every file",
        ] {
            assert!(
                !DOCS_USER_GUIDE.contains(retired),
                "USER_GUIDE.md still names the retired control {retired:?}"
            );
        }
        for current in [
            "**Checks to run**",
            "**All checks**",
            "**AI review only**",
            "**Deterministic checks only**",
            "**Full inspection**",
            "**Inspect every file**",
        ] {
            assert!(
                DOCS_USER_GUIDE.contains(current),
                "USER_GUIDE.md must name the current control {current:?}"
            );
        }
    }

    /// Pre-review fix 1: the run-mode list matches the Run mode select on feat and does not name
    /// the retired Background job or old Batch labels.
    #[test]
    fn the_guide_run_mode_options_match_the_inspection_screen() {
        for retired in [
            "**scan mode**",
            "Background job (walk away)",
            "Batch (50% off, async, API key required)",
        ] {
            assert!(
                !DOCS_USER_GUIDE.contains(retired),
                "USER_GUIDE.md still names the retired scan-mode text {retired:?}"
            );
        }
        for current in [
            "**Run mode**",
            "**Default (batch on the API backend, else parallel)**",
            "**Parallel (real time)**",
            "**Sequential (real time, slower, gentlest)**",
            "**Large inspection (same as Default)**",
            "**Batch (half price, API key required)**",
            "**This run**",
            "**2. Inspect**",
            "✓ picked for this inspection's size",
            "The Agent finder always inspects every file.",
        ] {
            assert!(
                DOCS_USER_GUIDE.contains(current),
                "USER_GUIDE.md must name the current Run mode label {current:?}"
            );
        }
    }
}
