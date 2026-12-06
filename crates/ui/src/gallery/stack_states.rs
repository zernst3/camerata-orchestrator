//! The `detected-stack/*` gallery state (#370, #723): the inspection setup's detected stack list,
//! drawn through the real component the results screen mounts, with the AI app chip and its
//! "Found in" line. Three made-up repos: one with AI libraries (a dev dependency among them and
//! more signals than the line names), a Supabase edge function that only calls a provider host,
//! and one with no AI use.

use dioxus::prelude::*;

use crate::cockpit::rules::StackView;
use crate::cockpit::scan::DetectedStacks;
use crate::test_harness;

#[derive(Clone, PartialEq, Props)]
struct PageProps {
    stacks: Vec<StackView>,
}

#[component]
fn DetectedStackStatePage(props: PageProps) -> Element {
    rsx! {
        div { class: "card review-settings-page",
            h2 { class: "panel-h", "Inspection" }
            DetectedStacks { stacks: props.stacks }
        }
    }
}

fn ai_app() -> String {
    let stacks: Vec<StackView> = serde_json::from_value(serde_json::json!([
        {
            "repo": "acme/chat-api",
            "languages": ["TypeScript"],
            "frameworks": ["AI app", "Express"],
            "ai_signals": [
                {"file": "package.json", "library": "openai", "kind": "dependency"},
                {"file": "package.json", "library": "@langchain/core", "kind": "dependency"},
                {"file": "evals/package.json", "library": "@anthropic-ai/sdk", "kind": "dev_dependency"},
                {"file": "src/summarize.ts", "library": "api.openai.com", "kind": "provider_host"}
            ]
        },
        {
            "repo": "acme/edge",
            "languages": ["TypeScript"],
            "frameworks": ["AI app", "Supabase"],
            "ai_signals": [
                {"file": "supabase/functions/chat/index.ts", "library": "npm:openai", "kind": "deno_import"},
                {"file": "supabase/functions/embed/index.ts", "library": "api.openai.com", "kind": "provider_host"}
            ]
        },
        {
            "repo": "acme/billing",
            "languages": ["TypeScript"],
            "frameworks": ["Express"]
        }
    ]))
    .expect("the gallery stacks");
    test_harness::render_props(DetectedStackStatePage, PageProps { stacks })
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![("detected-stack/ai-app", ai_app as fn() -> String)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_shows_the_chip_and_the_line_only_for_the_ai_repos() {
        let html = ai_app();
        assert_eq!(
            html.matches("scan-stack-ai").count() - css_mentions(&html),
            2
        );
        assert!(html.contains(
            "Found in: package.json (openai); package.json (@langchain/core); \
             evals/package.json (@anthropic-ai/sdk, dev dependency) and 1 more"
        ));
        assert!(html.contains(
            "Found in: npm:openai in supabase/functions/chat/index.ts; calls api.openai.com in \
             supabase/functions/embed/index.ts"
        ));
        assert_eq!(html.matches("Found in:").count(), 2);
    }

    /// How often the class name appears in the page's own stylesheet.
    fn css_mentions(html: &str) -> usize {
        crate::style::GLOBAL_CSS.matches("scan-stack-ai").count()
            * html.matches(crate::style::GLOBAL_CSS).count()
    }
}
