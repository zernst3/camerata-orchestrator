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

/// The provider is not determined, and the reason names `host` as what the code uses by default.
#[track_caller]
fn replaceable(site: &CallSite, host: &str) {
    let reason = site
        .provider
        .reason()
        .unwrap_or_else(|| panic!("the provider is settled: {site:#?}"))
        .as_str();
    assert!(
        reason.contains(&format!("`{host}`")) && reason.contains("default"),
        "{reason}"
    );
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
    assert_eq!(provider(&found[1]), Some("openai"));
    for site in [&found[0], &found[2]] {
        replaceable(site, "api.openai.com");
    }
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
    for site in &found {
        replaceable(site, "api.anthropic.com");
    }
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

// ── Following a name by scope (review round 1) ──────────────────────────────────────────────

/// A parameter of the same name in another function is not the constant: its request is not an
/// entry.
#[test]
fn a_parameter_of_the_same_name_is_not_the_constant() {
    let found = sites(&[(
        "src/ai.ts",
        "function ask() { const url = \"https://api.openai.com/v1/chat/completions\"; return fetch(url, { method: \"POST\", body: JSON.stringify({ model: \"acme-6\" }) }); }\n\
         function ping(url: string) { return fetch(url); }\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].location().line, 1);
    assert_eq!(found[0].model.value(), Some("acme-6"));
}

/// A second local `const` of the same name in another function is not the constant.
#[test]
fn a_second_local_binding_of_the_same_name_is_not_the_constant() {
    let found = sites(&[(
        "src/ai.ts",
        "const url = \"https://api.openai.com/v1/chat/completions\";\n\
         export const ask = () => fetch(url, { method: \"POST\", body: JSON.stringify({ model: \"acme-7\" }) });\n\
         export function ping() { const url = \"https://status.acme.dev/health\"; return fetch(url); }\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].location().line, 2);
    assert_eq!(found[0].model.value(), Some("acme-7"));
}

/// The positive twin: a module-level constant read inside a function is followed there.
#[test]
fn a_module_constant_read_inside_a_function_is_followed() {
    let found = sites(&[(
        "src/ai.ts",
        "const url = \"https://api.openai.com/v1/chat/completions\";\n\
         export function ask() { return fetch(url, { method: \"POST\", body: JSON.stringify({ model: \"acme-8\" }) }); }\n\
         export function other(path: string) { return fetch(path); }\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].location().line, 2);
    assert_eq!(provider(&found[0]), Some("openai"));
    assert_eq!(found[0].model.value(), Some("acme-8"));
}

/// A `let` written again elsewhere keeps its entry (recall), but the host at the call is not
/// settled, so the provider is not determined.
#[test]
fn a_url_written_again_keeps_the_entry_with_no_provider() {
    let site = one(
        "src/ai.ts",
        "let url = \"https://api.openai.com/v1/chat/completions\";\n\
         export function useLocal(next: string) { url = next; }\n\
         export const ask = () => fetch(url, { method: \"POST\", body: JSON.stringify({ model: \"acme-9\" }) });\n",
    );
    assert_eq!(site.location().line, 3);
    assert_eq!(site.library, "fetch");
    let reason = site
        .provider
        .reason()
        .map(|r| r.as_str())
        .unwrap_or_default();
    assert!(
        reason.contains("`url`") && reason.contains("assigned"),
        "{site:#?}"
    );
}

/// A keyword argument's name is not a reference to a variable of that name.
#[test]
fn a_python_keyword_name_is_not_the_constant() {
    let found = sites(&[(
        "app/ai.py",
        "import requests\n\
         url = \"https://api.openai.com/v1/chat/completions\"\n\
         def health():\n\
         \x20   return requests.get(url=\"https://status.acme.dev\")\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].location().line, 2, "{found:#?}");
    assert_eq!(found[0].library, PLAIN_HTTP);
}

/// A parameter of the same name, or a local assignment of it, is not the module constant.
#[test]
fn a_python_parameter_or_local_of_the_same_name_is_not_the_constant() {
    let found = sites(&[(
        "app/ai.py",
        "import requests\n\
         url = \"https://api.openai.com/v1/chat/completions\"\n\
         def ping(url):\n\
         \x20   return requests.get(url)\n\
         def status():\n\
         \x20   url = \"https://status.acme.dev\"\n\
         \x20   return requests.get(url)\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].location().line, 2, "{found:#?}");
}

/// The Python positive twin, and a module constant written again: the entry stays, its provider
/// not determined.
#[test]
fn a_python_module_constant_is_followed_and_a_rewrite_unsettles_it() {
    let site = one(
        "app/ai.py",
        "import requests\n\
         URL = \"https://api.openai.com/v1/chat/completions\"\n\
         def ask():\n\
         \x20   return requests.post(URL, json={\"model\": \"acme-10\"})\n",
    );
    assert_eq!(site.location().line, 4);
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model.value(), Some("acme-10"));

    let site = one(
        "app/ai.py",
        "import os, requests\n\
         URL = \"https://api.openai.com/v1/chat/completions\"\n\
         if os.environ.get(\"ACME_LOCAL\"):\n\
         \x20   URL = \"http://localhost:8080/v1/chat/completions\"\n\
         def ask():\n\
         \x20   return requests.post(URL, json={\"model\": \"acme-10\"})\n",
    );
    assert_eq!(site.location().line, 6);
    let reason = site
        .provider
        .reason()
        .map(|r| r.as_str())
        .unwrap_or_default();
    assert!(
        reason.contains("`URL`") && reason.contains("assigned"),
        "{site:#?}"
    );
}

// ── Other calls a host reaches: wrappers kept, sinks dropped (review round 1 ruling) ────────

/// A constant that reaches a request the reader reads and a wrapper it does not read: both are
/// entries, since a missed model call is worse than one extra row.
#[test]
fn a_wrapper_the_constant_also_reaches_is_kept() {
    let found = sites(&[(
        "src/ai.ts",
        "import { postJson } from \"./http\";\n\
         const BASE = \"https://api.openai.com/v1\";\n\
         export const ask = () => fetch(`${BASE}/chat/completions`, { method: \"POST\", body: JSON.stringify({ model: \"acme-11\" }) });\n\
         export const embed = () => postJson(BASE + \"/embeddings\", { input: \"x\" });\n",
    )]);
    let lines: Vec<(u32, &str)> = found
        .iter()
        .map(|s| (s.location().line, s.library.as_str()))
        .collect();
    assert_eq!(lines, [(3, "fetch"), (4, PLAIN_HTTP)], "{found:#?}");
    assert!(operation_reason(&found[1]).contains("`postJson`"));

    let found = sites(&[(
        "app/ai.py",
        "import requests\n\
         from app.http import post_json\n\
         BASE = \"https://api.openai.com/v1\"\n\
         def ask():\n\
         \x20   return requests.post(BASE + \"/chat/completions\", json={\"model\": \"acme-11\"})\n\
         def embed():\n\
         \x20   return post_json(BASE + \"/embeddings\", {\"input\": \"x\"})\n",
    )]);
    let lines: Vec<(u32, &str)> = found
        .iter()
        .map(|s| (s.location().line, s.library.as_str()))
        .collect();
    assert_eq!(lines, [(5, "requests"), (7, PLAIN_HTTP)], "{found:#?}");
}

/// The lines of the entries of a one-file repository.
fn lines_of(path: &str, source: &str) -> Vec<u32> {
    sites(&[(path, source)])
        .iter()
        .map(|s| s.location().line)
        .collect()
}

/// A sink (logging, an error, a print) is not a call: with a request it adds no entry, and alone
/// the entry is at the host.
#[track_caller]
fn sink_adds_no_entry(path: &str, constant: &str, request: &str, sink: &str) {
    // The host is on the constant's last line, and the request on the line after it.
    let host_line = u32::try_from(constant.lines().count()).unwrap();
    let with_request = format!("{constant}\n{request}\n{sink}\n");
    assert_eq!(
        lines_of(path, &with_request),
        [host_line + 1],
        "{with_request}"
    );
    let alone = format!("{constant}\n{sink}\n");
    assert_eq!(lines_of(path, &alone), [host_line], "{alone}");
}

const TS_CONSTANT: &str = "const URL_CHAT = \"https://api.openai.com/v1/chat/completions\";";
const TS_REQUEST: &str = "export const ask = () => fetch(URL_CHAT, { method: \"POST\", body: JSON.stringify({ model: \"acme-12\" }) });";
const PY_CONSTANT: &str = "URL_CHAT = \"https://api.openai.com/v1/chat/completions\"";
const PY_REQUEST: &str = "def ask(): return requests.post(URL_CHAT, json={\"model\": \"acme-12\"})";

#[test]
fn the_console_is_a_sink() {
    sink_adds_no_entry(
        "src/ai.ts",
        TS_CONSTANT,
        TS_REQUEST,
        "export const trace = () => console.debug(`calling ${URL_CHAT}`);",
    );
}

#[test]
fn a_logger_is_a_sink() {
    sink_adds_no_entry(
        "src/ai.ts",
        TS_CONSTANT,
        TS_REQUEST,
        "export const note = () => logger.info(\"calling\", URL_CHAT);",
    );
    sink_adds_no_entry(
        "src/ai.ts",
        TS_CONSTANT,
        TS_REQUEST,
        "export class Client { note() { this.log.warn({ url: URL_CHAT }); } }",
    );
    sink_adds_no_entry(
        "app/ai.py",
        &format!("import logging, requests\n{PY_CONSTANT}"),
        PY_REQUEST,
        "def note(): logging.getLogger(__name__).info(\"calling %s\", URL_CHAT)",
    );
    sink_adds_no_entry(
        "app/ai.py",
        &format!("import requests\n{PY_CONSTANT}"),
        PY_REQUEST,
        "def note(): logger.warning(\"calling %s\", URL_CHAT)",
    );
}

#[test]
fn an_error_is_a_sink() {
    sink_adds_no_entry(
        "src/ai.ts",
        TS_CONSTANT,
        TS_REQUEST,
        "export const fail = () => { throw new Error(`no answer from ${URL_CHAT}`); };",
    );
    sink_adds_no_entry(
        "app/ai.py",
        &format!("import requests\n{PY_CONSTANT}"),
        PY_REQUEST,
        "def fail(): raise RuntimeError(f\"no answer from {URL_CHAT}\")",
    );
}

#[test]
fn print_is_a_sink() {
    sink_adds_no_entry(
        "app/ai.py",
        &format!("import requests\n{PY_CONSTANT}"),
        PY_REQUEST,
        "def trace(): print(\"calling\", URL_CHAT)",
    );
}

// ── What the code at the call does not settle (review of the train) ─────────────────────────

const CHAT: &str = "https://api.openai.com/v1/chat/completions";

/// A parameter or a destructured local with the name of a top-level constant is not that
/// constant: neither the body nor the whole options object is read from it.
#[test]
fn a_parameter_named_as_a_constant_is_not_the_body_or_the_options() {
    for source in [
        format!("const payload = JSON.stringify({{ model: \"acme-1\" }});\nexport function send(payload) {{\n  return fetch(\"{CHAT}\", {{ method: \"POST\", body: payload }});\n}}\n"),
        format!("const options = {{ method: \"POST\", body: JSON.stringify({{ model: \"acme-1\" }}) }};\nexport function send(options) {{\n  return fetch(\"{CHAT}\", options);\n}}\n"),
        format!("const payload = JSON.stringify({{ model: \"acme-1\" }});\nexport function send({{ payload }}) {{\n  return fetch(\"{CHAT}\", {{ method: \"POST\", body: payload }});\n}}\n"),
        format!("const payload = JSON.stringify({{ model: \"acme-1\" }});\nexport function send(job) {{\n  const {{ payload }} = job;\n  return fetch(\"{CHAT}\", {{ method: \"POST\", body: payload }});\n}}\n"),
        format!("const payload = JSON.stringify({{ model: \"acme-1\" }});\nexport async function send(jobs) {{\n  for (const payload of jobs) {{\n    await fetch(\"{CHAT}\", {{ method: \"POST\", body: payload }});\n  }}\n}}\n"),
    ] {
        let site = one("src/ai.js", &source);
        assert_eq!(site.model.value(), None, "{source}\n{site:#?}");
        assert_eq!(provider(&site), Some("openai"), "{source}");
    }
    // The twins: the constants themselves, read inside a function.
    for source in [
        format!("const payload = JSON.stringify({{ model: \"acme-1\" }});\nexport function send() {{\n  return fetch(\"{CHAT}\", {{ method: \"POST\", body: payload }});\n}}\n"),
        format!("const options = {{ method: \"POST\", body: JSON.stringify({{ model: \"acme-1\" }}) }};\nexport function send() {{\n  return fetch(\"{CHAT}\", options);\n}}\n"),
    ] {
        assert_eq!(one("src/ai.js", &source).model.value(), Some("acme-1"), "{source}");
    }
    // Python reads a parameter the same way.
    let python = one(
        "app/ai.py",
        &format!("import requests\npayload = {{\"model\": \"acme-1\"}}\ndef send(payload):\n    return requests.post(\"{CHAT}\", json=payload)\n"),
    );
    assert_eq!(python.model.value(), None, "{python:#?}");
}

/// A spread after the body key can replace the body.
#[test]
fn a_spread_after_the_body_key_hides_the_model() {
    let after = one(
        "src/ai.js",
        &format!("export const send = (init) => fetch(\"{CHAT}\", {{ body: JSON.stringify({{ model: \"acme-1\" }}), ...init }});\n"),
    );
    assert!(
        model_reason(&after).contains("built outside this call"),
        "{after:#?}"
    );
    let before = one(
        "src/ai.js",
        &format!("export const send = (init) => fetch(\"{CHAT}\", {{ ...init, body: JSON.stringify({{ model: \"acme-1\" }}) }});\n"),
    );
    assert_eq!(before.model.value(), Some("acme-1"));
}

/// A URL another value can replace (an environment override, a branch that names no provider
/// host) keeps its entry and its model, and the provider is not determined.
#[test]
fn a_url_something_else_can_replace_has_no_settled_provider() {
    let post = "{ method: \"POST\", body: JSON.stringify({ model: \"acme-1\" }) }";
    for source in [
        format!("export const send = () => fetch(process.env.LLM_URL ?? \"{CHAT}\", {post});\n"),
        format!("export const send = (proxy) => fetch(proxy ? proxy : \"{CHAT}\", {post});\n"),
        format!("const URL_ = process.env.LLM_URL || \"{CHAT}\";\nexport const send = () => fetch(URL_, {post});\n"),
        format!("const HOST = \"{CHAT}\";\nexport const send = (url) => fetch(url ?? HOST, {post});\n"),
        format!("export const send = (base) => fetch(`${{base ?? \"https://api.openai.com/v1\"}}/chat/completions`, {post});\n"),
    ] {
        let site = one("src/ai.js", &source);
        assert_eq!(site.model.value(), Some("acme-1"), "{source}");
        replaceable(&site, "api.openai.com");
    }
    for source in [
        format!("import os, requests\nrequests.post(os.environ.get(\"LLM_URL\") or \"{CHAT}\", json={{\"model\": \"acme-1\"}})\n"),
        format!("import requests\ndef send(other):\n    return requests.post(other if other else \"{CHAT}\", json={{\"model\": \"acme-1\"}})\n"),
        "import os, requests\nBASE = os.getenv(\"LLM_URL\", \"https://api.openai.com/v1\")\ndef send():\n    return requests.post(f\"{BASE}/chat/completions\", json={\"model\": \"acme-1\"})\n".to_string(),
        format!("import os, requests\nrequests.post(os.environ.get(\"LLM_URL\", \"{CHAT}\"), json={{\"model\": \"acme-1\"}})\n"),
    ] {
        let site = one("app/ai.py", &source);
        assert_eq!(site.library, "requests", "{source}\n{site:#?}");
        assert_eq!(site.model.value(), Some("acme-1"), "{source}");
        replaceable(&site, "api.openai.com");
    }
    // A host no request in the file uses is replaced in the same way.
    replaceable(
        &one(
            "src/url.ts",
            &format!("export const URL_ = process.env.LLM_URL ?? \"{CHAT}\";\n"),
        ),
        "api.openai.com",
    );
}

/// A choice between constants that all name the same provider's hosts leaves the provider
/// settled: nothing else can take the URL's place.
#[test]
fn a_choice_between_hosts_of_one_provider_keeps_the_provider() {
    let js = one(
        "src/ai.js",
        &format!("const CHAT = \"{CHAT}\";\nconst EMBED = \"https://api.openai.com/v1/embeddings\";\nexport const send = (chat) => fetch(chat ? CHAT : EMBED, {{ method: \"POST\", body: \"\" }});\n"),
    );
    assert_eq!(provider(&js), Some("openai"), "{js:#?}");
    let python = one(
        "app/ai.py",
        &format!("import requests\nCHAT = \"{CHAT}\"\nEMBED = \"https://api.openai.com/v1/embeddings\"\ndef send(chat):\n    return requests.post(CHAT if chat else EMBED, json={{\"model\": \"acme-1\"}})\n"),
    );
    assert_eq!(provider(&python), Some("openai"), "{python:#?}");
}

/// A default export of a host is listed at the literal, like a named one; the module a
/// re-export names is not a host.
#[test]
fn a_default_export_of_a_host_is_an_entry() {
    let site = one("src/endpoint.ts", &format!("export default \"{CHAT}\";\n"));
    assert_eq!(site.library, PLAIN_HTTP);
    assert_eq!(provider(&site), Some("openai"));
    none(
        "src/again.ts",
        "export { chat } from \"https://api.openai.com/v1/mod.js\";\n",
    );
}
