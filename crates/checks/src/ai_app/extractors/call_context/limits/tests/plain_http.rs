//! Calls over plain HTTP, with no SDK.

use super::{one, one_of, table};

const URL: &str = "https://api.openai.com/v1/chat/completions";

#[test]
fn fetch_reads_the_cap_in_the_body_and_the_signal() {
    let ts = |body: &str, options: &str| {
        format!("export async function ask(q, req) {{\n  return fetch(\"{URL}\", {{ method: \"POST\", body: JSON.stringify({{ model: \"gpt-4o\", messages: []{body} }}){options} }});\n}}\n")
    };
    let cases = [
        ("none", ts("", ""), "none / open / n/a"),
        ("a cap", ts(", max_tokens: 500", ""), "set:2 / open / n/a"),
        (
            "a timed signal",
            ts(", max_tokens: 500", ", signal: AbortSignal.timeout(9000)"),
            "set:2 / set:2 / n/a",
        ),
        (
            "the visitor's signal",
            ts(", max_tokens: 500", ", signal: req.signal"),
            "set:2 / open / n/a",
        ),
        (
            "a body from elsewhere",
            format!(
                "export const ask = (body) => fetch(\"{URL}\", {{ method: \"POST\", body }});\n"
            ),
            "open / open / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

/// The address says which request it is. An address whose documentation was not read is open.
#[test]
fn the_address_says_which_key_holds_the_cap() {
    let ts = |url: &str, body: &str| {
        format!("export const ask = (q) => fetch(\"{url}\", {{ method: \"POST\", body: JSON.stringify({{ {body} }}) }});\n")
    };
    let cases = [
        ("responses", ts("https://api.openai.com/v1/responses", "model: \"gpt-4o\", input: q"), "none / open / n/a"),
        ("responses, set", ts("https://api.openai.com/v1/responses", "model: \"gpt-4o\", input: q, max_output_tokens: 5"), "set:1 / open / n/a"),
        ("embeddings", ts("https://api.openai.com/v1/embeddings", "model: \"text-embedding-3-small\", input: q"), "n/a / open / n/a"),
        ("anthropic requires it", ts("https://api.anthropic.com/v1/messages", "model: \"claude-opus-4-1\", messages: []"), "open / open / n/a"),
        ("gemini", ts("https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent", "contents: []"), "none / open / n/a"),
        ("gemini, set", ts("https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent", "contents: [], generationConfig: { maxOutputTokens: 5 }"), "set:1 / open / n/a"),
        ("a provider whose default was not read", ts("https://api.groq.com/openai/v1/chat/completions", "model: \"llama\", messages: []"), "open / open / n/a"),
        ("a provider whose default was not read, set", ts("https://api.groq.com/openai/v1/chat/completions", "model: \"llama\", messages: [], max_tokens: 5"), "set:1 / open / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

#[test]
fn axios_got_and_ky_have_their_own_defaults() {
    let ts = |import: &str, call: &str| format!("{import}\nexport const ask = (q) => {call};\n");
    let body = "{ model: \"gpt-4o\", messages: [], max_tokens: 5 }";
    let axios = "import axios from \"axios\";";
    let cases = [
        (
            "axios has none",
            ts(axios, &format!("axios.post(\"{URL}\", {body})")),
            "set:2 / none / n/a",
        ),
        (
            "axios, options with none",
            ts(
                axios,
                &format!("axios.post(\"{URL}\", {body}, {{ headers }})"),
            ),
            "set:2 / none / n/a",
        ),
        (
            "axios, set",
            ts(
                axios,
                &format!("axios.post(\"{URL}\", {body}, {{ headers, timeout: 9000 }})"),
            ),
            "set:2 / set:2 / n/a",
        ),
        (
            "axios, zero is none",
            ts(
                axios,
                &format!("axios.post(\"{URL}\", {body}, {{ timeout: 0 }})"),
            ),
            "set:2 / off:2 / n/a",
        ),
        (
            "axios, options from elsewhere",
            ts(axios, &format!("axios.post(\"{URL}\", {body}, config)")),
            "set:2 / open / n/a",
        ),
        (
            "axios, one object",
            ts(
                axios,
                &format!(
                    "axios({{ method: \"post\", url: \"{URL}\", data: {body}, timeout: 9000 }})"
                ),
            ),
            "set:2 / set:2 / n/a",
        ),
        (
            "ky has ten seconds",
            ts(
                "import ky from \"ky\";",
                &format!("ky.post(\"{URL}\", {{ json: {body} }})"),
            ),
            "set:2 / library / n/a",
        ),
        (
            "ky, turned off",
            ts(
                "import ky from \"ky\";",
                &format!("ky.post(\"{URL}\", {{ json: {body}, timeout: false }})"),
            ),
            "set:2 / off:2 / n/a",
        ),
        (
            "got has none",
            ts(
                "import got from \"got\";",
                &format!("got.post(\"{URL}\", {{ json: {body} }})"),
            ),
            "set:2 / none / n/a",
        ),
        (
            "got, set",
            ts(
                "import got from \"got\";",
                &format!("got.post(\"{URL}\", {{ json: {body}, timeout: {{ request: 9000 }} }})"),
            ),
            "set:2 / set:2 / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

/// A limit set once for every request, in this file or in another one.
#[test]
fn a_shared_axios_default_or_hook_leaves_the_call_alone() {
    let call = format!("import axios from \"axios\";\nexport const ask = (q) => axios.post(\"{URL}\", {{ model: \"gpt-4o\", messages: [], max_tokens: 5 }});\n");
    assert_eq!(one("src/ask.ts", &call), "set:2 / none / n/a");
    for setup in [
        "import axios from \"axios\";\naxios.defaults.timeout = 9000;\n",
        "import axios from \"axios\";\naxios.interceptors.request.use(addLimits);\n",
    ] {
        assert_eq!(
            one_of(&[("src/ask.ts", call.as_str()), ("src/setup.ts", setup)]),
            "set:2 / open / n/a",
            "{setup}"
        );
    }
}

#[test]
fn python_http_clients_have_their_own_defaults() {
    let py = |import: &str, body: &str| format!("import {import}\ndef ask(q):\n{body}\n");
    let json = "json={\"model\": \"gpt-4o\", \"messages\": [], \"max_tokens\": 5}";
    let cases = [
        ("requests has none", py("requests", &format!("    return requests.post(\"{URL}\", {json})")), "set:3 / none / n/a"),
        ("requests, set", py("requests", &format!("    return requests.post(\"{URL}\", {json}, timeout=9)")), "set:3 / set:3 / n/a"),
        ("requests, two numbers", py("requests", &format!("    return requests.post(\"{URL}\", {json}, timeout=(3, 27))")), "set:3 / set:3 / n/a"),
        ("requests, none said", py("requests", &format!("    return requests.post(\"{URL}\", {json}, timeout=None)")), "set:3 / off:3 / n/a"),
        ("requests, from a setting", py("requests", &format!("    return requests.post(\"{URL}\", {json}, timeout=float(os.environ[\"LIMIT\"]))")), "set:3 / set:3 / n/a"),
        ("httpx has five seconds", py("httpx", &format!("    return httpx.post(\"{URL}\", {json})")), "set:3 / library / n/a"),
        ("httpx, turned off", py("httpx", &format!("    return httpx.post(\"{URL}\", {json}, timeout=None)")), "set:3 / off:3 / n/a"),
        ("an httpx client turned off", py("httpx", &format!("    with httpx.Client(timeout=None) as client:\n        return client.post(\"{URL}\", {json})")), "set:4 / off:3 / n/a"),
        ("a session has none of its own", py("requests", &format!("    session = requests.Session()\n    return session.post(\"{URL}\", {json})")), "set:4 / none / n/a"),
        ("a session with an adapter", py("requests", &format!("    session = requests.Session()\n    session.mount(\"https://\", TimedAdapter())\n    return session.post(\"{URL}\", {json})")), "set:5 / open / n/a"),
        ("aiohttp has five minutes", py("aiohttp", &format!("    async with aiohttp.ClientSession() as session:\n        return await session.post(\"{URL}\", {json})")), "set:4 / library / n/a"),
        ("no cap", py("requests", &format!("    return requests.post(\"{URL}\", json={{\"model\": \"gpt-4o\", \"messages\": []}}, timeout=9)")), "none / set:3 / n/a"),
        ("a payload in a variable", py("requests", &format!("    payload = {{\"model\": \"gpt-4o\", \"messages\": [], \"max_tokens\": 5}}\n    return requests.post(\"{URL}\", json=payload, timeout=9)")), "set:3 / set:4 / n/a"),
        ("a payload in a string", py("requests", &format!("    return requests.post(\"{URL}\", data=json.dumps({{\"model\": \"gpt-4o\", \"messages\": [], \"max_tokens\": 5}}), timeout=9)")), "set:3 / set:3 / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/ask.py", &cases);
}

#[test]
fn a_tool_loop_over_plain_http_is_found() {
    assert_eq!(
        one(
            "supabase/functions/agent/index.ts",
            &format!("export async function run(messages) {{\n  while (true) {{\n    const reply = await fetch(\"{URL}\", {{ method: \"POST\", body: JSON.stringify({{ model: \"gpt-4o\", messages, tools, max_tokens: 5 }}) }}).then((r) => r.json());\n    if (!reply.choices[0].message.tool_calls) return reply;\n    messages.push({{ role: \"tool\", content: \"\" }});\n  }}\n}}\n")
        ),
        "set:3 / open / none"
    );
}

/// A request that only asks which models there are uses no model.
#[test]
fn a_request_that_uses_no_model_needs_no_limit() {
    for call in [
        "fetch(\"https://api.openai.com/v1/models\", { method: \"HEAD\" })",
        "fetch(\"https://api.openai.com/v1/models\")",
    ] {
        assert_eq!(
            one(
                "src/status.ts",
                &format!("export const up = () => {call};\n")
            ),
            "n/a / n/a / n/a",
            "{call}"
        );
    }
    // Gemini's addresses name a model under the same word.
    assert_eq!(
        one(
            "src/ask.ts",
            "export const ask = (b) => fetch(\"https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent\", { method: \"POST\", body: JSON.stringify({ contents: b }) });\n"
        ),
        "none / open / n/a"
    );
}

/// A host handed to a helper of another file: nothing about the request is shown.
#[test]
fn a_request_the_map_does_not_read_is_open() {
    assert_eq!(
        one(
            "src/ask.ts",
            &format!("import {{ callModel }} from \"./http\";\nexport const ask = (q) => callModel(\"{URL}\", q);\n")
        ),
        "open / open / open"
    );
}

/// A session whose own request function is replaced may carry a time limit in it.
#[test]
fn a_session_with_a_replaced_function_is_open() {
    assert_eq!(
        one(
            "app/ask.py",
            &format!("import requests\nfrom functools import partial\nsession = requests.Session()\nsession.post = partial(session.post, timeout=9)\ndef ask(q):\n    return session.post(\"{URL}\", json={{\"model\": \"gpt-4o\", \"messages\": [], \"max_tokens\": 5}})\n")
        ),
        "set:6 / open / n/a"
    );
}

/// Requests that write no answer are not asked for a limit on it (review of PR 1746).
#[test]
fn files_stores_and_counted_tokens_need_no_limit() {
    for url in [
        "https://api.openai.com/v1/files",
        "https://api.openai.com/v1/vector_stores/vs_1/files",
        "https://api.openai.com/v1/threads",
        "https://api.openai.com/v1/models/gpt-4o",
    ] {
        assert_eq!(
            super::one(
                "src/a.ts",
                &format!(
                    "export const a = (b) => fetch(\"{url}\", {{ method: \"POST\", body: b }});\n"
                )
            ),
            "n/a / n/a / n/a",
            "{url}"
        );
    }
    assert_eq!(
        super::one(
            "src/a.ts",
            "import Anthropic from \"@anthropic-ai/sdk\";\nconst c = new Anthropic();\nexport const a = (messages) => c.messages.countTokens({ model: \"claude-opus-4-1\", messages });\n"
        ),
        "n/a / n/a / n/a"
    );
}
