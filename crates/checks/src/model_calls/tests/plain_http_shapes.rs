//! Plain HTTP calls (#723): the URL and body shapes each reader follows, and the places it stops
//! with a reason. Every key and model id here is made up.

use super::*;

#[track_caller]
fn operation_reason(site: &CallSite) -> String {
    site.operation
        .reason()
        .map(|r| r.as_str().to_string())
        .unwrap_or_else(|| panic!("expected no kind, got {:?}", site.operation))
}

// ── JavaScript and TypeScript ───────────────────────────────────────────────────────────────

/// A base URL with an environment override (`??`, `||`) and `new URL(path, base)`.
#[test]
fn a_url_with_a_fallback_or_built_by_new_url_reaches_the_request() {
    let found = sites(&[(
        "src/ai.ts",
        "const BASE = process.env.ACME_BASE ?? \"https://api.openai.com/v1\";\n\
         const ALT = process.env.ACME_ALT || \"https://api.openai.com/v1\";\n\
         export const a = () => fetch(`${BASE}/embeddings`, { method: \"POST\", body: JSON.stringify({ model: \"acme-1\" }) });\n\
         export const b = () => fetch(new URL(\"/v1/embeddings\", \"https://api.openai.com\").href, { method: \"POST\", body: JSON.stringify({ model: \"acme-2\" }) });\n\
         export const c = () => fetch(new URL(ALT).toString(), { method: \"POST\", body: JSON.stringify({ model: \"acme-3\" }) });\n",
    )]);
    let models: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(
        models,
        [Some("acme-1"), Some("acme-2"), Some("acme-3")],
        "{found:#?}"
    );
    assert!(found.iter().all(|s| s.library == "fetch"));
}

/// A request whose URL is one of two provider hosts the code chooses at runtime is one entry,
/// its provider not determined.
#[test]
fn a_request_to_one_of_two_providers_is_one_entry() {
    let site = one(
        "src/ai.ts",
        "export const ask = (fast: boolean) => fetch(fast ? \"https://api.groq.com/openai/v1/chat/completions\" : \"https://api.openai.com/v1/chat/completions\", { method: \"POST\", body: JSON.stringify({ model: \"acme-4\" }) });\n",
    );
    let reason = site.provider.reason().unwrap().as_str().to_string();
    assert!(reason.contains("more than one model API host"), "{reason}");
    let kind = operation_reason(&site);
    assert!(
        kind.contains("`api.groq.com` or `api.openai.com`"),
        "{kind}"
    );
}

/// A constant used by a request and by other code: the request is the entry, the other use is
/// not one.
#[test]
fn a_host_used_by_a_request_and_a_log_gives_only_the_request() {
    let site = one(
        "src/ai.ts",
        "const URL_CHAT = \"https://api.openai.com/v1/chat/completions\";\n\
         export const ask = () => { console.log(URL_CHAT); return fetch(URL_CHAT, { method: \"POST\", body: JSON.stringify({ model: \"acme-5\" }) }); };\n",
    );
    assert_eq!(site.library, "fetch");
}

/// Options spread from elsewhere may carry the body: the model is not determined.
#[test]
fn options_with_a_spread_and_no_body_key_are_built_elsewhere() {
    let site = one(
        "src/ai.ts",
        "export const ask = (init: RequestInit) => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", ...init });\n",
    );
    assert!(model_reason(&site).contains("built outside this call"));
    let site = one(
        "src/ai.ts",
        "export const ask = (init: RequestInit) => fetch(\"https://api.openai.com/v1/chat/completions\", init);\n",
    );
    assert!(model_reason(&site).contains("built outside this call"));
}

/// ky's and got's instances made with a provider prefix are entries at the instance.
#[test]
fn ky_and_got_instances_with_a_provider_prefix_are_entries() {
    let found = sites(&[(
        "src/ai.ts",
        "import ky from \"ky\";\n\
         import got from \"got\";\n\
         export const a = ky.create({ prefixUrl: \"https://api.mistral.ai/v1\" });\n\
         export const b = got.extend({ prefixUrl: \"https://api.mistral.ai/v1\" });\n",
    )]);
    let libraries: Vec<&str> = found.iter().map(|s| s.library.as_str()).collect();
    assert_eq!(libraries, ["ky", "got"]);
    assert!(found
        .iter()
        .all(|s| operation_reason(s).contains("instance")));
}

/// An axios config object held in a constant, then passed to axios.
#[test]
fn an_axios_config_in_a_constant_reaches_the_request() {
    let site = one(
        "src/ai.js",
        "const axios = require(\"axios\");\n\
         const CONFIG = { method: \"post\", url: \"https://api.openai.com/v1/moderations\", data: { model: \"acme-mod-1\" } };\n\
         module.exports = () => axios(CONFIG);\n",
    );
    assert_eq!(site.library, "axios");
    assert_eq!(site.model, literal("acme-mod-1"));
    assert_eq!(site.location().line, 3);
}

/// A provider host passed to an SDK method's request options is listed once, by the SDK reader.
#[test]
fn a_host_in_an_sdk_calls_options_adds_no_second_entry() {
    let site = one(
        "src/ai.ts",
        "import OpenAI from \"openai\";\n\
         const client = new OpenAI();\n\
         export const ask = () => client.chat.completions.create({ model: \"acme-6\", messages: [] }, { baseURL: \"https://api.openai.com/v1\" });\n",
    );
    assert_eq!(site.library, "openai");
}

/// A Vercel AI SDK provider made with the provider's own base URL is read by the SDK table.
#[test]
fn an_ai_sdk_provider_factory_with_a_base_url_adds_no_entry() {
    none(
        "src/ai.ts",
        "import { createOpenAI } from \"@ai-sdk/openai\";\nexport const acme = createOpenAI({ baseURL: \"https://api.openai.com/v1\" });\n",
    );
}

// ── Python ──────────────────────────────────────────────────────────────────────────────────

/// `request` and `stream` take the method first; `requests` takes positional data.
#[test]
fn python_method_first_requests_and_positional_data_are_read() {
    let found = sites(&[(
        "app/calls.py",
        "import httpx\n\
         import requests\n\
         URL = \"https://api.openai.com/v1/chat/completions\"\n\
         BODY = {\"model\": \"acme-7\"}\n\n\
         def a():\n\
         \x20   return requests.request(\"POST\", URL, json={\"model\": \"acme-8\"})\n\n\
         def b():\n\
         \x20   return requests.post(URL, BODY)\n\n\
         def c():\n\
         \x20   with httpx.stream(\"POST\", URL, json=BODY) as r:\n\
         \x20       return r.read()\n",
    )]);
    let libraries: Vec<&str> = found.iter().map(|s| s.library.as_str()).collect();
    assert_eq!(libraries, ["requests", "requests", "httpx"], "{found:#?}");
    assert_eq!(found[0].model, literal("acme-8"));
    for site in &found[1..] {
        assert_eq!(
            site.model,
            ModelId::FromConstant {
                name: "BODY[\"model\"]".into(),
                value: "acme-7".into()
            }
        );
    }
}

/// A client kept on `self`, a URL built with `.format`, `urljoin` and an `or` fallback.
#[test]
fn python_url_builders_and_a_client_on_self_are_followed() {
    let found = sites(&[(
        "app/client.py",
        "import os\n\
         from urllib.parse import urljoin\n\
         import requests\n\
         BASE = os.getenv(\"ACME_BASE\") or \"https://api.anthropic.com/v1\"\n\n\
         class Acme:\n\
         \x20   def __init__(self):\n\
         \x20       self.session = requests.Session()\n\n\
         \x20   def a(self):\n\
         \x20       return self.session.post(\"{}/messages\".format(BASE), json={\"model\": \"acme-9\"})\n\n\
         \x20   def b(self):\n\
         \x20       return self.session.post(urljoin(BASE, \"messages\"), json={\"model\": \"acme-10\"})\n",
    )]);
    let models: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(models, [Some("acme-9"), Some("acme-10")], "{found:#?}");
    assert!(found.iter().all(|s| s.library == "requests"));
    assert_eq!(found[0].location().scope, Scope::function(["Acme", "a"]));
}

/// An httpx client made with a provider base URL is an entry at the client; a splat of keyword
/// arguments hides the body.
#[test]
fn python_instances_and_hidden_bodies_say_so() {
    let found = sites(&[(
        "app/calls.py",
        "import httpx\n\
         import requests\n\
         client = httpx.Client(base_url=\"https://api.mistral.ai/v1\")\n\n\
         def a(**options):\n\
         \x20   return requests.post(\"https://api.mistral.ai/v1/chat/completions\", **options)\n\n\
         def b(raw):\n\
         \x20   return requests.post(\"https://api.mistral.ai/v1/chat/completions\", data=raw)\n",
    )]);
    assert_eq!(found.len(), 3, "{found:#?}");
    assert_eq!(found[0].library, "httpx");
    assert!(operation_reason(&found[0]).contains("instance"));
    assert!(model_reason(&found[1]).contains("built outside this call"));
    assert!(model_reason(&found[2]).contains("built outside this call"));
}

/// Python imports of the request functions by name.
#[test]
fn a_python_request_function_imported_by_name_is_read() {
    let site = one(
        "app/a.py",
        "from requests import post\npost(\"https://api.openai.com/v1/embeddings\", json={\"model\": \"acme-11\"})\n",
    );
    assert_eq!(site.library, "requests");
    assert_eq!(site.model, literal("acme-11"));
}
