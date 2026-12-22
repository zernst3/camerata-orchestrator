//! AC5: a prompt holding a made-up secret-shaped string never puts it anywhere in the map.
//! Prompts are the client's own text and can hold pasted keys, so the extractor never copies
//! prompt text: not in a kind, a size, a reason or a name.

use super::*;

/// A made-up key in a vendor shape, built at run time so this source file holds no key.
pub(crate) fn made_up_key() -> String {
    ["sk", "ant", "api03", "Zq9XwV7tR2mK4pL8nB6cD1fG3hJ5"].join("-")
}

#[test]
fn a_secret_in_an_inline_prompt_never_reaches_the_map() {
    let key = made_up_key();
    let source = format!(
        "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst PRIMER = \"Use the key {key} for lookups.\";\nexport async function f(q) {{\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: `Key: {key}. Then ${{PRIMER}}` }}, {{ role: \"user\", content: q }}],\n  }});\n}}\n"
    );
    let inv = inventory(&[("src/f.ts", &source)]);
    assert!(!inv.map.call_sites()[0].prompts.items.is_empty());
    let json = inv.map.to_json().unwrap();
    assert!(!json.contains(&key), "{json}");
    assert!(!json.contains("Zq9XwV7tR2mK4pL8nB6cD1fG3hJ5"), "{json}");
}

#[test]
fn a_secret_in_a_template_file_or_a_python_prompt_never_reaches_the_map() {
    let key = made_up_key();
    let py = format!(
        "import anthropic\n\nclient = anthropic.Anthropic()\n\n\ndef f(q):\n    return client.messages.create(\n        model=\"acme-large-1\",\n        max_tokens=10,\n        system=open(\"prompts/k.txt\").read() + \"{key}\",\n        messages=[{{\"role\": \"user\", \"content\": f\"{key} {{q}}\"}}],\n    )\n"
    );
    let template = format!("Use {key} always.");
    let inv = inventory(&[("app/f.py", &py), ("prompts/k.txt", &template)]);
    assert!(!inv.map.call_sites()[0].prompts.items.is_empty());
    let json = inv.map.to_json().unwrap();
    assert!(!json.contains(&key), "{json}");
}

/// A template path that looks like a key is never copied into the kind or a reason.
#[test]
fn a_secret_shaped_template_path_is_not_copied() {
    let key = made_up_key();
    let source = format!(
        "import fs from \"node:fs\";\nimport OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function f() {{\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: fs.readFileSync(\"{key}.txt\", \"utf8\") }}],\n  }});\n}}\n"
    );
    let inv = inventory(&[("src/f.ts", &source)]);
    let json = inv.map.to_json().unwrap();
    assert!(!json.contains(&key), "{json}");
    let prompt = &inv.map.call_sites()[0].prompts.items[0];
    assert!(prompt.kind.reason().is_some(), "{:?}", prompt.kind);
}
