//! Model gateways (PO, 2026-12-22 on #723): a call through a gateway the host table knows has the
//! gateway as its provider, and a call through a service it does not know is named in the list of
//! what was not checked. Nothing is passed over without a word.

use super::*;

const LOVABLE: &str = "https://ai.gateway.lovable.dev/v1";

/// What the map says it did not check, as (file, reason).
fn not_checked(files: &[(&str, &str)]) -> Vec<(String, String)> {
    inventory(files)
        .unread
        .into_iter()
        .map(|u| (u.file, u.reason.to_string()))
        .collect()
}

#[test]
fn a_fetch_to_lovables_gateway_is_an_entry() {
    let site = one(
        "supabase/functions/chat/index.ts",
        &format!("Deno.serve(async (req) => {{\n  const {{ messages }} = await req.json();\n  return fetch(\"{LOVABLE}/chat/completions\", {{ method: \"POST\", headers: {{ Authorization: `Bearer ${{Deno.env.get(\"LOVABLE_API_KEY\")}}` }}, body: JSON.stringify({{ model: \"google/gemini-2.5-flash\", messages, stream: true }}) }});\n}});\n"),
    );
    assert_eq!(provider(&site), Some("lovable"));
    assert_eq!(site.library, "fetch");
    assert_eq!(site.model, literal("google/gemini-2.5-flash"));
}

/// The gateway is the provider of the call, however the SDK is pointed at it.
#[test]
fn an_sdk_pointed_at_a_gateway_has_the_gateway_as_its_provider() {
    let call = "c.chat.completions.create({ model: \"google/gemini-2.5-flash\", messages: [] });\n";
    for source in [
        format!("import OpenAI from \"npm:openai@4\";\nconst c = new OpenAI({{ apiKey: k, baseURL: \"{LOVABLE}\" }});\n{call}"),
        format!("import OpenAI from \"openai\";\nconst GATEWAY = \"{LOVABLE}\";\nconst c = new OpenAI({{ baseURL: GATEWAY }});\n{call}"),
        format!("import OpenAI from \"openai\";\nconst c = make();\nfunction make() {{ return new OpenAI({{ baseURL: \"{LOVABLE}\" }}); }}\n{call}"),
    ] {
        let site = one("src/ai.ts", &source);
        assert_eq!(provider(&site), Some("lovable"), "{source}");
        assert_eq!(site.library, "openai");
        assert_eq!(site.model, literal("google/gemini-2.5-flash"));
    }
    let site = one(
        "app/ai.py",
        "from openai import OpenAI\nc = OpenAI(base_url=\"https://openrouter.ai/api/v1\")\nc.chat.completions.create(model=\"openai/gpt-4o\", messages=[])\n",
    );
    assert_eq!(provider(&site), Some("openrouter"));
}

/// The AI SDK's provider made for a gateway, as app builders write it.
#[test]
fn an_ai_sdk_provider_made_for_a_gateway_has_the_gateway_as_its_provider() {
    for (import, maker) in [
        (
            "import { createOpenAI } from \"@ai-sdk/openai\";",
            "createOpenAI",
        ),
        (
            "import { createOpenAICompatible } from \"@ai-sdk/openai-compatible\";",
            "createOpenAICompatible",
        ),
    ] {
        let site = one(
            "src/ai.server.ts",
            &format!("import {{ generateText }} from \"ai\";\n{import}\nconst gateway = {maker}({{ name: \"lovable\", baseURL: \"{LOVABLE}\" }});\nexport const ask = (q) => generateText({{ model: gateway(\"google/gemini-3-flash\"), prompt: q }});\n"),
        );
        assert_eq!(provider(&site), Some("lovable"), "{maker}");
        assert_eq!(site.model, literal("google/gemini-3-flash"));
    }
}

/// An address the code does not settle still leaves the provider not determined.
#[test]
fn an_sdk_pointed_at_an_address_the_code_does_not_show_stays_not_determined() {
    for base in [
        "process.env.LLM_URL",
        "process.env.LLM_URL ?? \"https://ai.gateway.lovable.dev/v1\"",
        "\"https://llm.acme.dev/v1\"",
    ] {
        let site = one(
            "src/ai.ts",
            &format!("import OpenAI from \"openai\";\nconst c = new OpenAI({{ baseURL: {base} }});\nc.chat.completions.create({{ model: \"m\", messages: [] }});\n"),
        );
        assert!(
            site.provider.reason().is_some(),
            "{base}: {:?}",
            site.provider
        );
    }
    // The library's own address changes nothing.
    let site = one(
        "src/ai.ts",
        "import OpenAI from \"openai\";\nconst c = new OpenAI({ baseURL: \"https://api.openai.com/v1\" });\nc.chat.completions.create({ model: \"m\", messages: [] });\n",
    );
    assert_eq!(provider(&site), Some("openai"));
}

const UNKNOWN: &str =
    "This looks like a model call through a service that we don't know. It was not checked.";

/// An unknown service is named once for each place, and is no entry of the map.
#[test]
fn a_call_through_an_unknown_service_is_named_as_not_checked() {
    let cases = [
        ("src/a.ts", "export const ask = (b) => fetch(\"https://llm.acme.dev/v1/chat/completions\", { method: \"POST\", body: b });\n", 1),
        ("src/b.ts", "import { BASE } from \"./config\";\nexport const ask = (b) =>\n  fetch(`${BASE}/chat/completions`, { method: \"POST\", body: b });\n", 3),
        ("app/c.py", "import os, requests\ndef ask(b):\n    return requests.post(os.environ[\"LLM\"] + \"/v1/messages\", json=b)\n", 3),
        ("app/d.py", "import httpx\ndef ask(b, base):\n    return httpx.post(f\"{base}/v1/responses\", json=b)\n", 3),
    ];
    for (path, source, line) in cases {
        let inv = inventory(&[(path, source)]);
        assert!(inv.map.call_sites().is_empty(), "{path}");
        assert_eq!(
            not_checked(&[(path, source)]),
            [(path.to_string(), format!("{UNKNOWN} (line {line})"))]
        );
    }
}

/// What is no unknown service: the app's own path, a known host, a base the file itself shows to
/// be a known host, a comment and a route the app serves.
#[test]
fn what_the_map_knows_is_never_called_unknown() {
    for (path, source) in [
        ("src/a.ts", "export const ask = (b) => fetch(\"/api/chat/completions\", { method: \"POST\", body: b });\n".to_string()),
        ("src/b.ts", format!("export const ask = (b) => fetch(\"{LOVABLE}/chat/completions\", {{ method: \"POST\", body: b }});\n")),
        ("src/c.ts", format!("const BASE = \"{LOVABLE}\";\nexport const ask = (b) => fetch(`${{BASE}}/chat/completions`, {{ method: \"POST\", body: b }});\n")),
        ("src/d.ts", "// https://llm.acme.dev/v1/chat/completions\nexport const a = 1;\n".to_string()),
        ("src/e.ts", "app.post(\"/v1/chat/completions\", handler);\n".to_string()),
        ("app/f.py", "def f():\n    \"\"\"https://llm.acme.dev/v1/chat/completions\"\"\"\n".to_string()),
    ] {
        assert_eq!(not_checked(&[(path, source.as_str())]), [], "{path}");
    }
}

/// The address is the client's own text: a user name or a key in it is not repeated.
#[test]
fn an_unknown_address_is_never_copied() {
    let source = "export const ask = (b) => fetch(\"https://user:sk-acmeFAKEfake0123@llm.acme.dev/v1/chat/completions\", { body: b });\n";
    let text = format!("{:?}", inventory(&[("src/a.ts", source)]));
    assert!(
        !text.contains("sk-acme") && !text.contains("llm.acme"),
        "{text}"
    );
}

/// Lovable's key with no call the map reads, and Base44's own model service.
#[test]
fn an_app_builders_service_with_no_call_shown_is_named_as_not_checked() {
    let key = "import { ask } from \"./shared\";\nexport const run = () => ask(process.env.LOVABLE_API_KEY);\n";
    let found = not_checked(&[("src/run.ts", key)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0]
            .1
            .contains("the key that Lovable makes for an app's model calls"),
        "{found:?}"
    );
    let base44 = "import { base44 } from \"@/api/base44Client\";\nexport const sum = (t) => base44.integrations.Core.InvokeLLM({ prompt: t });\n";
    let found = not_checked(&[("src/sum.ts", base44)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("Base44's own service"), "{found:?}");
    // The key beside a call the map reads says nothing more.
    let both = format!("export const ask = (b) => fetch(\"{LOVABLE}/chat/completions\", {{ headers: {{ Authorization: process.env.LOVABLE_API_KEY }}, body: b }});\n");
    assert_eq!(not_checked(&[("src/ask.ts", both.as_str())]), []);
}
