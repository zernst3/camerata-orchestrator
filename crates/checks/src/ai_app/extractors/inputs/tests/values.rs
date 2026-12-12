//! Names only: the map never holds the value of a traced variable, only its name.

use super::*;

#[test]
fn no_traced_value_reaches_the_map() {
    let source = "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst TONE = \"zz-tone-value-417\";\nexport async function f() {\n  const greeting = \"zz-greeting-value-905\";\n  const order = { id: \"zz-order-value-338\" };\n  const answer = await client.chat.completions.create({\n    model: \"acme-chat-small-1\",\n    messages: [{ role: \"user\", content: `${TONE} ${greeting} ${order.id} ${process.env.ACME_REGION ?? \"zz-default-value-226\"}` }],\n  });\n  return answer;\n}\n";
    let inv = inventory(&[("src/f.ts", source)]);
    let site = &inv.map.call_sites()[0];
    assert!(!site.inputs.items.is_empty(), "{:#?}", site.inputs);
    let json = inv.map.to_json().unwrap();
    for value in [
        "zz-tone-value-417",
        "zz-greeting-value-905",
        "zz-order-value-338",
        "zz-default-value-226",
    ] {
        assert!(!json.contains(value), "{value} in {json}");
    }
    let names: Vec<&str> = site.inputs.items.iter().map(|i| i.name.as_str()).collect();
    assert!(names.contains(&"TONE"), "{names:?}");
    assert!(names.contains(&"process.env.ACME_REGION"), "{names:?}");
}

#[test]
fn no_traced_value_reaches_the_map_in_python() {
    let source = "from openai import OpenAI\n\nclient = OpenAI()\nTONE = \"zz-tone-value-417\"\n\n\ndef f():\n    lookup = {\"zz-key-value-118\": \"zz-dict-value-552\"}\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": TONE + lookup[\"zz-key-value-118\"]}],\n    )\n";
    let json = inventory(&[("app/f.py", source)]).map.to_json().unwrap();
    for value in ["zz-tone-value-417", "zz-dict-value-552"] {
        assert!(!json.contains(value), "{value} in {json}");
    }
}

/// A name the code writes as a string key is copied only when it is short and not shaped like
/// a key or token.
#[test]
fn a_secret_shaped_key_name_is_not_copied() {
    let key = crate::ai_app::extractors::prompts::tests::made_up_key();
    let source = format!(
        "from flask import Flask, request\nfrom openai import OpenAI\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n@app.post(\"/k\")\ndef k():\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{{\"role\": \"user\", \"content\": request.json[\"{key}\"]}}],\n    )\n"
    );
    let inv = inventory(&[("app/k.py", &source)]);
    let json = inv.map.to_json().unwrap();
    assert!(!json.contains(&key), "{json}");
    let inputs = &inv.map.call_sites()[0].inputs;
    assert_eq!(inputs.items.len(), 1, "{inputs:#?}");
    assert_eq!(inputs.items[0].source, InputSource::RequestField);
}
