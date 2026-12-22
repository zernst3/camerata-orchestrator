//! The AI map's prompt and input sections (#459, #461) never carry text out of a prompt, so a
//! key pasted into a prompt never reaches the package. This holds the serialized map to the
//! release gate's own secrets check, with a control that the check sees the key when it is there.

use camerata_checks::arch_checker::RepoView;
use camerata_checks::model_calls::{model_call_inventory, AiAppDomain};

use super::secrets::json_problems;

/// A made-up key in a vendor shape, built at run time so this source file holds no key.
fn made_up_key() -> String {
    ["sk", "ant", "api03", "Zq9XwV7tR2mK4pL8nB6cD1fG3hJ5"].join("-")
}

/// The serialized map of one file whose prompts and inputs hold `key`.
fn map_json(key: &str) -> serde_json::Value {
    let source = format!(
        "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst PRIMER = \"Use the key {key} for lookups.\";\nexport async function reply(req) {{\n  const token_{tail} = req.body.question;\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [\n      {{ role: \"system\", content: `Key: {key}. Then ${{PRIMER}}` }},\n      {{ role: \"user\", content: token_{tail} }},\n    ],\n  }});\n}}\n",
        tail = "Zq9XwV7tR2mK4pL8nB6cD1fG3hJ5",
    );
    let files = vec![("src/reply.ts".to_string(), source)];
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let inventory = model_call_inventory(&repo, AiAppDomain::Armed).expect("armed gives a map");
    let site = &inventory.map.call_sites()[0];
    assert!(!site.prompts.items.is_empty(), "{:#?}", site.prompts);
    assert!(!site.inputs.items.is_empty(), "{:#?}", site.inputs);
    serde_json::from_str(&inventory.map.to_json().expect("the map serializes")).unwrap()
}

#[test]
fn a_key_in_a_prompt_leaves_the_serialized_map_clean_for_the_release_gate() {
    let key = made_up_key();
    let value = map_json(&key);
    let text = value.to_string();
    assert!(!text.contains(&key), "{text}");
    assert!(!text.contains("Zq9XwV7tR2mK4pL8nB6cD1fG3hJ5"), "{text}");
    let problems = json_problems("ai-map.json", &value);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The control: the same check refuses a document that does hold the key, so a clean result
/// above is the map's doing, not a check that sees nothing.
#[test]
fn the_release_gate_check_sees_the_key_when_a_document_holds_it() {
    let value = serde_json::json!({ "prompt": format!("Use {} always.", made_up_key()) });
    assert!(!json_problems("ai-map.json", &value).is_empty());
}
