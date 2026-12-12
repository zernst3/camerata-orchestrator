//! #1069, from the PR 1034 review: from AI SDK 5.0 `streamUI` ships from its own package,
//! `@ai-sdk/rsc`, and the `ai/rsc` subpath is gone. Before #1069 no row listed `@ai-sdk/rsc`,
//! so a `streamUI` call from it with a model gave no entry at all, while the same call from
//! `ai/rsc` was an entry (an unlisted function of the `ai` row, #1025). Every model id is made
//! up (`acme-*`).

use super::*;

/// The not-determined reason of a call site's operation, or a panic naming what it was.
#[track_caller]
fn operation_reason(site: &CallSite) -> String {
    match site.operation.reason() {
        Some(reason) => reason.as_str().to_string(),
        None => panic!(
            "expected a not-determined operation, got {:?}",
            site.operation
        ),
    }
}

/// The issue's own case: `streamUI` from `@ai-sdk/rsc` with a model is one generation entry,
/// its provider and model id read from the model value as for the `ai` row's functions.
#[test]
fn stream_ui_from_the_rsc_package_is_a_generation_entry() {
    let src = "import { streamUI } from \"@ai-sdk/rsc\";\n\
import { openai } from \"@ai-sdk/openai\";\n\
export async function answer() {\n  \
const result = await streamUI({ model: openai(\"acme-ui-1\"), prompt: \"x\", text: ({ content }) => content });\n  \
return result.value;\n\
}\n";
    let site = one("app/actions.tsx", src);
    assert_eq!(site.library, "@ai-sdk/rsc");
    assert_eq!(operation(&site), Some(Operation::Generation));
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-ui-1"));
}

/// A namespace import, a `require` and an alias read the same way.
#[test]
fn stream_ui_from_the_rsc_package_through_any_import_form_is_a_generation_entry() {
    let namespace = "import * as rsc from \"@ai-sdk/rsc\";\n\
export const go = () => rsc.streamUI({ model: \"acme/gateway-ui\", prompt: \"x\" });\n";
    let required = "const { streamUI } = require(\"@ai-sdk/rsc\");\n\
module.exports = () => streamUI({ model: \"acme/required-ui\", prompt: \"x\" });\n";
    let aliased = "import { streamUI as render } from \"@ai-sdk/rsc\";\n\
import { anthropic } from \"@ai-sdk/anthropic\";\n\
export const go = () => render({ model: anthropic(\"acme-aliased-ui\"), prompt: \"x\" });\n";
    for (path, src, model) in [
        ("app/a.ts", namespace, "acme/gateway-ui"),
        ("app/b.js", required, "acme/required-ui"),
        ("app/c.tsx", aliased, "acme-aliased-ui"),
    ] {
        let site = one(path, src);
        assert_eq!(site.library, "@ai-sdk/rsc", "{src}");
        assert_eq!(operation(&site), Some(Operation::Generation), "{src}");
        assert_eq!(site.model, literal(model), "{src}");
    }
    let site = one("app/c.tsx", aliased);
    assert_eq!(provider(&site), Some("anthropic"));
}

/// A function the `@ai-sdk/rsc` row does not list, called with a `model` key, fails closed as
/// #1025 says for every listed module: an entry with the operation not determined, its library
/// the package and its provider read from the model value.
#[test]
fn an_unlisted_function_of_the_rsc_package_fails_closed() {
    let src = "import { acmeStreamView } from \"@ai-sdk/rsc\";\n\
import { openai } from \"@ai-sdk/openai\";\n\
export const go = () => acmeStreamView({ model: openai(\"acme-view-1\"), prompt: \"x\" });\n";
    let site = one("app/view.tsx", src);
    assert_eq!(site.library, "@ai-sdk/rsc");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-view-1"));
    let reason = operation_reason(&site);
    assert!(reason.contains("`acmeStreamView`"), "{reason}");
    assert!(reason.contains("`@ai-sdk/rsc`"), "{reason}");
    assert!(
        reason.contains("is not in the table of SDK functions"),
        "{reason}"
    );
}

/// The twin: the package's functions that call no model (state, streamable values, the
/// provider component and the client hooks), and an unlisted function with no `model` key,
/// give no entry.
#[test]
fn the_rsc_package_functions_without_a_model_are_not_entries() {
    let src = "import {\n  \
createAI, createStreamableUI, createStreamableValue, getAIState, getMutableAIState,\n  \
readStreamableValue, useActions, useAIState, useStreamableValue, useSyncUIState, useUIState,\n  \
acmeStreamView,\n\
} from \"@ai-sdk/rsc\";\n\
export const AI = createAI({ actions: {}, initialAIState: [], initialUIState: [] });\n\
export function go() {\n  \
const ui = createStreamableUI();\n  \
const value = createStreamableValue(\"x\");\n  \
getAIState();\n  \
getMutableAIState().done([]);\n  \
readStreamableValue(value.value);\n  \
useActions();\n  \
useAIState();\n  \
useStreamableValue(value.value);\n  \
useSyncUIState();\n  \
useUIState();\n  \
acmeStreamView({ prompt: \"x\" });\n  \
return ui.value;\n\
}\n";
    none("app/state.tsx", src);
}

/// The `ai/rsc` subpath stays read for client code on AI SDK 4.x: its `streamUI` with a model
/// is an entry of the `ai` row, an unlisted function of a path inside it (#1025).
#[test]
fn stream_ui_from_the_older_ai_rsc_subpath_stays_an_entry() {
    let src = "import { streamUI } from \"ai/rsc\";\n\
import { openai } from \"@ai-sdk/openai\";\n\
export const go = () => streamUI({ model: openai(\"acme-ui-4\"), prompt: \"x\" });\n";
    let site = one("app/legacy.tsx", src);
    assert_eq!(site.library, "ai");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-ui-4"));
    let reason = operation_reason(&site);
    assert!(reason.contains("`streamUI`"), "{reason}");
    assert!(reason.contains("`ai/rsc`"), "{reason}");
}
