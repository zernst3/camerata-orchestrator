//! Plain HTTP calls to a model API with no SDK (#723): a request to a host in the reviewed
//! provider table is an entry in the map. Recall first: a host the code names in a request this
//! extractor cannot read is still an entry, with what it could not read said in a reason, and is
//! never dropped. Every key and model id here is made up.

use super::*;
use crate::ai_app::inventory::Runtime;

/// The reason a call site's operation is not determined.
#[track_caller]
fn operation_reason(site: &CallSite) -> String {
    site.operation
        .reason()
        .unwrap_or_else(|| panic!("expected no kind, got {:?}", site.operation))
        .as_str()
        .to_string()
}

#[track_caller]
fn provider_reason(site: &CallSite) -> String {
    site.provider
        .reason()
        .unwrap_or_else(|| panic!("expected no provider, got {:?}", site.provider))
        .as_str()
        .to_string()
}

#[track_caller]
fn at_line(site: &CallSite, line: u32) {
    assert_eq!(site.location().line, line, "{site:#?}");
}

// ── JavaScript and TypeScript ───────────────────────────────────────────────────────────────

/// AC: an edge function with only a `fetch` to a provider host has an entry at the fetch, with
/// the provider the host names, the model its body names and the edge function runtime.
#[test]
fn an_edge_function_fetch_to_a_provider_host_is_an_entry() {
    let site = one(
        "supabase/functions/greet/index.ts",
        "Deno.serve(async () => {\n\
         \x20 const res = await fetch(\"https://api.openai.com/v1/chat/completions\", {\n\
         \x20   method: \"POST\",\n\
         \x20   headers: { Authorization: `Bearer ${Deno.env.get(\"ACME_KEY\")}` },\n\
         \x20   body: JSON.stringify({ model: \"acme-chat-small-1\", messages: [] }),\n\
         \x20 });\n\
         \x20 return res;\n\
         });\n",
    );
    at_line(&site, 2);
    assert_eq!(site.language, Language::TypeScript);
    assert_eq!(site.library, "fetch");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-chat-small-1"));
    let reason = operation_reason(&site);
    assert!(reason.contains("api.openai.com"), "{reason}");
    assert!(reason.contains("plain HTTP"), "{reason}");
    assert_eq!(site.context.runtime.value(), Some(&Runtime::EdgeFunction));
}

/// The scope of a fetch follows the identity rule: the callback passed to `Deno.serve` is named
/// by its call.
#[test]
fn a_fetch_entry_has_the_scope_of_its_function() {
    let site = one(
        "supabase/functions/greet/index.ts",
        "async function ask(text: string) {\n\
         \x20 return fetch(\"https://api.anthropic.com/v1/messages\", { method: \"POST\", body: JSON.stringify({ model: \"acme-1\", text }) });\n\
         }\n",
    );
    assert_eq!(site.location().scope, Scope::function(["ask"]));
    assert_eq!(provider(&site), Some("anthropic"));
}

/// A URL built from a same-file constant (a template or `+`) reaches the request: the entry is
/// at the fetch, once per request that uses it.
#[test]
fn a_url_built_from_a_constant_gives_an_entry_at_each_request() {
    let found = sites(&[(
        "src/ai.ts",
        "const BASE = \"https://api.anthropic.com/v1\";\n\
         export const ask = (q: string) =>\n\
         \x20 fetch(`${BASE}/messages`, { method: \"POST\", body: JSON.stringify({ model: \"acme-2\", q }) });\n\
         export const count = (q: string) =>\n\
         \x20 fetch(BASE + \"/messages/count_tokens\", { method: \"POST\", body: JSON.stringify({ model: \"acme-2\", q }) });\n",
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    at_line(&found[0], 3);
    at_line(&found[1], 5);
    for site in &found {
        assert_eq!(site.library, "fetch");
        assert_eq!(provider(site), Some("anthropic"));
        assert_eq!(site.model, literal("acme-2"));
    }
}

/// A whole URL held in a constant, then passed to `fetch` and to `new Request`.
#[test]
fn a_url_constant_passed_to_fetch_or_a_request_is_an_entry() {
    let found = sites(&[(
        "src/ai.js",
        "const URL_CHAT = \"https://api.mistral.ai/v1/chat/completions\";\n\
         export function a(q) { return fetch(URL_CHAT, { method: \"POST\", body: JSON.stringify({ model: \"acme-3\", q }) }); }\n\
         export function b(q) { return fetch(new Request(URL_CHAT, { method: \"POST\", body: JSON.stringify({ model: \"acme-4\", q }) })); }\n",
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert_eq!(found[0].language, Language::JavaScript);
    assert_eq!(found[0].model, literal("acme-3"));
    assert_eq!(found[1].library, "fetch");
    assert_eq!(found[1].model, literal("acme-4"));
    assert!(found.iter().all(|s| provider(s) == Some("mistral")));
}

/// `window.fetch` and `globalThis.fetch` are `fetch`.
#[test]
fn fetch_on_the_global_object_is_fetch() {
    for callee in ["window.fetch", "globalThis.fetch", "self.fetch"] {
        let site = one(
            "src/ai.ts",
            &format!(
                "export const ask = () => {callee}(\"https://api.openai.com/v1/embeddings\", {{ method: \"POST\", body: JSON.stringify({{ model: \"acme-embed-1\" }}) }});\n"
            ),
        );
        assert_eq!(site.library, "fetch", "{callee}");
        assert_eq!(site.model, literal("acme-embed-1"), "{callee}");
    }
}

/// axios: the data argument of `post`, the `data` key of a config object and the `url` key.
#[test]
fn axios_requests_are_entries_with_the_model_of_their_data() {
    let found = sites(&[(
        "src/ai.ts",
        "import axios from \"axios\";\n\
         export const a = () => axios.post(\"https://api.openai.com/v1/chat/completions\", { model: \"acme-5\", messages: [] });\n\
         export const b = () => axios({ method: \"post\", url: \"https://api.groq.com/openai/v1/chat/completions\", data: { model: \"acme-6\" } });\n\
         export const c = () => axios.request({ url: \"https://api.cohere.com/v2/chat\", data: { model: \"acme-7\" } });\n",
    )]);
    assert_eq!(found.len(), 3, "{found:#?}");
    assert!(found.iter().all(|s| s.library == "axios"));
    assert_eq!(found[0].model, literal("acme-5"));
    assert_eq!(provider(&found[0]), Some("openai"));
    assert_eq!(found[1].model, literal("acme-6"));
    assert_eq!(provider(&found[1]), Some("groq"));
    assert_eq!(found[2].model, literal("acme-7"));
    assert_eq!(provider(&found[2]), Some("cohere"));
}

/// ky and got send JSON under `json`; ofetch takes the body as an object.
#[test]
fn ky_got_and_ofetch_requests_are_entries() {
    let found = sites(&[(
        "src/ai.ts",
        "import ky from \"ky\";\n\
         import got from \"got\";\n\
         import { ofetch } from \"ofetch\";\n\
         export const a = () => ky.post(\"https://api.openai.com/v1/chat/completions\", { json: { model: \"acme-8\" } });\n\
         export const b = () => got.post(\"https://api.openai.com/v1/chat/completions\", { json: { model: \"acme-9\" } });\n\
         export const c = () => ofetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", body: { model: \"acme-10\" } });\n",
    )]);
    let libraries: Vec<&str> = found.iter().map(|s| s.library.as_str()).collect();
    assert_eq!(libraries, ["ky", "got", "ofetch"], "{found:#?}");
    let models: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(models, [Some("acme-8"), Some("acme-9"), Some("acme-10")]);
}

/// The body read through a same-file constant, an environment default and a body the request
/// builds elsewhere.
#[test]
fn the_model_of_a_body_follows_the_model_id_rules() {
    let found = sites(&[(
        "src/ai.ts",
        "const PAYLOAD = { model: \"acme-11\", messages: [] };\n\
         const H = \"https://api.openai.com/v1/chat/completions\";\n\
         export const a = () => fetch(H, { method: \"POST\", body: JSON.stringify(PAYLOAD) });\n\
         export const b = () => fetch(H, { method: \"POST\", body: JSON.stringify({ model: process.env.ACME_MODEL ?? \"acme-12\" }) });\n\
         export const c = (req: Request) => fetch(H, { method: \"POST\", body: JSON.stringify(req.body) });\n\
         export const d = (raw: string) => fetch(H, { method: \"POST\", body: raw });\n",
    )]);
    assert_eq!(found.len(), 4, "{found:#?}");
    assert_eq!(
        found[0].model,
        ModelId::FromConstant {
            name: "PAYLOAD.model".into(),
            value: "acme-11".into()
        }
    );
    assert_eq!(
        found[1].model,
        ModelId::EnvironmentDefault {
            variable: "ACME_MODEL".into(),
            default: "acme-12".into()
        }
    );
    assert!(model_reason(&found[2]).contains("built outside this call"));
    assert!(
        model_reason(&found[3]).contains("body"),
        "{:?}",
        found[3].model
    );
}

/// A request with no body (a HEAD or GET to a provider host) is still an entry: the operation
/// and the model are not determined.
#[test]
fn a_request_with_no_body_is_an_entry_with_no_model() {
    let site = one(
        "src/status.ts",
        "export const up = () => fetch(\"https://api.openai.com/v1/models\", { method: \"HEAD\" });\n",
    );
    assert_eq!(site.library, "fetch");
    assert!(model_reason(&site).contains("no body"), "{:?}", site.model);
    assert!(!site.operation.is_determined());
}

/// A model in a body that names no `model` key is not read from anywhere else (the URL path
/// of the Gemini API carries it): not determined.
#[test]
fn a_body_with_no_model_key_says_so() {
    let site = one(
        "src/gemini.ts",
        "export const ask = () => fetch(\"https://generativelanguage.googleapis.com/v1beta/models/acme-flash:generateContent\", { method: \"POST\", body: JSON.stringify({ contents: [] }) });\n",
    );
    assert_eq!(provider(&site), Some("google"));
    assert!(
        model_reason(&site).contains("`model` key"),
        "{:?}",
        site.model
    );
}

/// The customer's own cloud deployment serves models of more than one provider, as the SDK's
/// hosted clients do.
#[test]
fn a_cloud_deployment_host_leaves_the_provider_not_determined() {
    for url in [
        "https://acme-east.openai.azure.com/openai/deployments/chat/chat/completions",
        "https://bedrock-runtime.us-east-1.amazonaws.com/model/acme/invoke",
        "https://us-central1-aiplatform.googleapis.com/v1/projects/acme",
    ] {
        let site = one(
            "src/cloud.ts",
            &format!("export const ask = () => fetch(\"{url}\", {{ method: \"POST\", body: \"{{}}\" }});\n"),
        );
        let reason = provider_reason(&site);
        assert!(reason.contains("own cloud"), "{url}: {reason}");
    }
}

/// Recall first: a host passed to a function this extractor does not read as a request (a
/// wrapper from another file) is an entry at that call, with the reason.
#[test]
fn a_host_passed_to_an_unread_function_is_an_entry_at_that_call() {
    let site = one(
        "supabase/functions/ask/index.ts",
        "import { postJson } from \"../_shared/http.ts\";\n\
         Deno.serve(async (req) => postJson(\"https://api.mistral.ai/v1/chat/completions\", await req.json()));\n",
    );
    at_line(&site, 2);
    assert_eq!(site.library, PLAIN_HTTP);
    assert_eq!(provider(&site), Some("mistral"));
    let reason = operation_reason(&site);
    assert!(reason.contains("`postJson`"), "{reason}");
    assert!(site.model.value().is_none());
}

/// Recall first: a host the file names but never passes to a request it shows (an exported
/// constant used elsewhere) is an entry at the host, never dropped.
#[test]
fn a_host_no_request_in_the_file_uses_is_an_entry_at_the_host() {
    let site = one(
        "src/config.ts",
        "export const settings = {\n\
         \x20 region: \"eu\",\n\
         \x20 chatEndpoint: \"https://api.openai.com/v1/chat/completions\",\n\
         };\n",
    );
    at_line(&site, 3);
    assert_eq!(site.library, PLAIN_HTTP);
    assert_eq!(provider(&site), Some("openai"));
    let reason = operation_reason(&site);
    assert!(reason.contains("not shown in this file"), "{reason}");
    assert!(model_reason(&site).contains("not shown in this file"));
}

/// An HTTP client instance made with a provider base URL: its requests are not followed, so the
/// entry is at the instance.
#[test]
fn an_instance_made_with_a_provider_base_url_is_an_entry_at_the_instance() {
    let site = one(
        "src/ai.ts",
        "import axios from \"axios\";\n\
         export const api = axios.create({ baseURL: \"https://api.openai.com/v1\" });\n",
    );
    assert_eq!(site.library, "axios");
    assert!(operation_reason(&site).contains("instance"));
}

/// An SDK client given the provider's own base URL is read by the SDK table: its calls are
/// entries, and the base URL adds none.
#[test]
fn an_sdk_clients_base_url_adds_no_entry() {
    let site = one(
        "src/ai.ts",
        "import OpenAI from \"openai\";\n\
         const client = new OpenAI({ baseURL: \"https://api.openai.com/v1\" });\n\
         export const ask = () => client.chat.completions.create({ model: \"acme-13\", messages: [] });\n",
    );
    assert_eq!(site.library, "openai");
    at_line(&site, 3);
}

/// Negative twins: a host in a comment, a look-alike host, the app's own endpoint and a
/// provider host in test code give no entry.
#[test]
fn no_entry_without_a_provider_host_in_product_code() {
    none(
        "src/a.ts",
        "// fetch(\"https://api.openai.com/v1/chat/completions\")\n/* https://api.anthropic.com */\nexport const x = 1;\n",
    );
    none(
        "src/b.ts",
        "export const ask = () => fetch(\"https://api.openai.com.acme.dev/v1/chat\", { body: JSON.stringify({ model: \"m\" }) });\n",
    );
    none(
        "src/c.ts",
        "export const ask = () => fetch(\"/api/chat\", { method: \"POST\", body: JSON.stringify({ model: \"acme-1\" }) });\n",
    );
    none(
        "src/d.test.ts",
        "fetch(\"https://api.openai.com/v1/chat/completions\", { body: JSON.stringify({ model: \"m\" }) });\n",
    );
    none(
        "node_modules/acme/index.js",
        "fetch(\"https://api.openai.com/v1/chat/completions\");\n",
    );
}

/// The gate holds: a repository the domain is not armed on has no map at all.
#[test]
fn a_plain_http_call_in_an_unarmed_repository_has_no_map() {
    let files = vec![(
        "src/a.ts".to_string(),
        "fetch(\"https://api.openai.com/v1/chat/completions\");\n".to_string(),
    )];
    let repo = RepoView {
        spec: "acme/sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    assert_eq!(model_call_inventory(&repo, AiAppDomain::NotArmed), None);
}

// ── Python ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_requests_post_to_a_provider_host_is_an_entry() {
    let site = one(
        "app/reply.py",
        "import requests\n\n\
         def reply(text):\n\
         \x20   return requests.post(\"https://api.openai.com/v1/chat/completions\", json={\"model\": \"acme-chat-1\", \"messages\": []})\n",
    );
    at_line(&site, 4);
    assert_eq!(site.language, Language::Python);
    assert_eq!(site.library, "requests");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-chat-1"));
    assert_eq!(site.location().scope, Scope::function(["reply"]));
}

/// An httpx client used as a context manager, a URL built with an f-string from a module
/// constant and a body held in a module constant.
#[test]
fn an_httpx_client_request_follows_its_constants() {
    let site = one(
        "app/summary.py",
        "import httpx\n\
         BASE = \"https://api.anthropic.com/v1\"\n\
         PAYLOAD = {\"model\": \"acme-14\", \"max_tokens\": 10}\n\n\
         async def summarize():\n\
         \x20   async with httpx.AsyncClient() as client:\n\
         \x20       return await client.post(f\"{BASE}/messages\", json=PAYLOAD)\n",
    );
    at_line(&site, 7);
    assert_eq!(site.library, "httpx");
    assert_eq!(provider(&site), Some("anthropic"));
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "PAYLOAD[\"model\"]".into(),
            value: "acme-14".into()
        }
    );
}

#[test]
fn an_aiohttp_session_and_urllib_requests_are_entries() {
    let found = sites(&[(
        "app/calls.py",
        "import json\n\
         import aiohttp\n\
         import urllib.request\n\n\
         async def a():\n\
         \x20   async with aiohttp.ClientSession() as session:\n\
         \x20       return await session.post(\"https://api.mistral.ai/v1/chat/completions\", json={\"model\": \"acme-15\"})\n\n\
         def b():\n\
         \x20   req = urllib.request.Request(\"https://api.mistral.ai/v1/chat/completions\", data=json.dumps({\"model\": \"acme-16\"}).encode())\n\
         \x20   return urllib.request.urlopen(req)\n",
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert_eq!(found[0].library, "aiohttp");
    assert_eq!(found[0].model, literal("acme-15"));
    assert_eq!(found[1].library, "urllib");
    assert_eq!(found[1].model, literal("acme-16"));
}

#[test]
fn a_python_host_passed_to_an_unread_function_or_never_used_is_an_entry() {
    let found = sites(&[(
        "app/wrap.py",
        "from .http import post_json\n\
         CHAT_URL = \"https://api.mistral.ai/v1/chat/completions\"\n\n\
         def a(body):\n\
         \x20   return post_json(\"https://api.openai.com/v1/chat/completions\", body)\n",
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().all(|s| s.library == PLAIN_HTTP));
    at_line(&found[0], 2);
    assert!(operation_reason(&found[0]).contains("not shown in this file"));
    at_line(&found[1], 5);
    assert!(operation_reason(&found[1]).contains("`post_json`"));
}

#[test]
fn a_python_sdk_clients_base_url_adds_no_entry() {
    let site = one(
        "app/ai.py",
        "from openai import OpenAI\n\
         client = OpenAI(base_url=\"https://api.openai.com/v1\")\n\
         client.chat.completions.create(model=\"acme-17\", messages=[])\n",
    );
    assert_eq!(site.library, "openai");
}

#[test]
fn a_python_host_in_a_comment_or_docstring_gives_no_entry() {
    none(
        "app/notes.py",
        "\"\"\"Calls https://api.openai.com/v1/chat/completions upstream.\"\"\"\n# requests.post(\"https://api.anthropic.com/v1/messages\")\nX = 1\n",
    );
}
