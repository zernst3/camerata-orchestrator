//! The time limit.

use super::{one, table};

#[test]
fn a_library_with_a_documented_default_is_never_without_a_limit() {
    let ts = |client: &str, second: &str| {
        format!("import OpenAI from \"openai\";\nconst openai = new OpenAI({client});\nexport const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], max_tokens: 5 }}{second});\n")
    };
    let cases = [
        ("the default", ts("", ""), "set:3 / library / n/a"),
        ("on the client", ts("{ timeout: 20 * 1000 }", ""), "set:3 / set:2 / n/a"),
        ("on the call", ts("", ", { timeout: 20000 }"), "set:3 / set:3 / n/a"),
        ("the call wins over the client", ts("{ timeout: 20000 }", ", { timeout: 5000 }"), "set:3 / set:3 / n/a"),
        ("call options without one", ts("{ timeout: 20000 }", ", { maxRetries: 1 }"), "set:3 / set:2 / n/a"),
        ("call options from elsewhere", ts("", ", options"), "set:3 / open / n/a"),
        ("on a copy of the client", "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = () => openai.withOptions({ timeout: 5000 }).chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 });\n".to_string(), "set:3 / set:3 / n/a"),
        ("undefined keeps the default", ts("{ timeout: undefined }", ""), "set:3 / library / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

#[test]
fn python_none_turns_the_default_off() {
    let py = |client: &str, args: &str| {
        format!("import httpx\nfrom openai import OpenAI\nclient = OpenAI({client})\ndef ask(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=5{args})\n")
    };
    let cases = [
        ("the default", py("", ""), "set:5 / library / n/a"),
        ("on the client", py("timeout=20.0", ""), "set:5 / set:3 / n/a"),
        ("a timeout object", py("timeout=httpx.Timeout(60.0, read=5.0)", ""), "set:5 / set:3 / n/a"),
        ("an empty timeout object", py("timeout=httpx.Timeout(None)", ""), "set:5 / off:3 / n/a"),
        ("on the call", py("", ", timeout=5"), "set:5 / set:5 / n/a"),
        ("turned off on the client", py("timeout=None", ""), "set:5 / off:3 / n/a"),
        ("turned off on the call", py("timeout=20", ", timeout=None"), "set:5 / off:5 / n/a"),
        ("turned off on the client, set on the call", py("timeout=None", ", timeout=9"), "set:5 / set:5 / n/a"),
        ("an http client of its own", py("http_client=shared_http", ""), "set:5 / open / n/a"),
        ("on a copy of the client", "from openai import OpenAI\nclient = OpenAI(timeout=None)\ndef ask(q):\n    return client.with_options(timeout=5.0).chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=5)\n".to_string(), "set:4 / set:4 / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/ask.py", &cases);
}

/// Google's SDKs document no time limit of their own.
#[test]
fn a_library_with_no_default_needs_one_in_the_code() {
    let ts = |client: &str, config: &str, wrap: (&str, &str)| {
        format!("import {{ GoogleGenAI }} from \"@google/genai\";\nconst ai = new GoogleGenAI({client});\nexport const ask = (q, signal) => {}ai.models.generateContent({{ model: \"gemini-2.0-flash\", contents: q, config: {{ maxOutputTokens: 5{config} }} }}){};\n", wrap.0, wrap.1)
    };
    let plain = ("", "");
    let cases = [
        ("none", ts("{ apiKey: k }", "", plain), "set:3 / none / n/a"),
        (
            "no client options at all",
            ts("", "", plain),
            "set:3 / none / n/a",
        ),
        (
            "on the client",
            ts("{ httpOptions: { timeout: 9000 } }", "", plain),
            "set:3 / set:2 / n/a",
        ),
        (
            "on the call",
            ts("", ", httpOptions: { timeout: 9000 }", plain),
            "set:3 / set:3 / n/a",
        ),
        (
            "a timed signal",
            ts("", ", abortSignal: AbortSignal.timeout(9000)", plain),
            "set:3 / set:3 / n/a",
        ),
        (
            "a signal the caller passes",
            ts("", ", abortSignal: signal", plain),
            "set:3 / open / n/a",
        ),
        (
            "raced against a timer",
            ts("", "", ("Promise.race([", ", rejectAfter(9000)])")),
            "set:3 / open / n/a",
        ),
        (
            "in a helper that times it",
            ts("", "", ("withTimeout(() => ", ", 9000)")),
            "set:3 / open / n/a",
        ),
        (
            "the app's own proxy, which may end it",
            ts("{ httpOptions: { baseUrl: \"/api/ai\" } }", "", plain),
            "set:3 / open / n/a",
        ),
        (
            "client settings from elsewhere",
            ts("options", "", plain),
            "set:3 / open / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

#[test]
fn a_controller_that_a_timer_aborts_is_a_time_limit() {
    assert_eq!(
        one(
            "src/ask.ts",
            "import { GoogleGenAI } from \"@google/genai\";\nconst ai = new GoogleGenAI({ apiKey: k });\nexport async function ask(q) {\n  const controller = new AbortController();\n  const timer = setTimeout(() => controller.abort(), 9000);\n  return ai.models.generateContent({ model: \"gemini-2.0-flash\", contents: q, config: { maxOutputTokens: 5, abortSignal: controller.signal } });\n}\n"
        ),
        "set:6 / set:6 / n/a"
    );
}

#[test]
fn python_time_limits_around_the_call_are_read() {
    let py = |body: &str| {
        format!("import asyncio\nfrom google import genai\nclient = genai.Client()\nasync def ask(q):\n{body}\n")
    };
    let call = "client.aio.models.generate_content(model=\"gemini-2.0-flash\", contents=q, config={\"max_output_tokens\": 5})";
    let cases = [
        (
            "none",
            py(&format!("    return await {call}")),
            "set:5 / none / n/a",
        ),
        (
            "wait_for",
            py(&format!(
                "    return await asyncio.wait_for({call}, timeout=9)"
            )),
            "set:5 / set:5 / n/a",
        ),
        (
            "wait_for with a second argument",
            py(&format!("    return await asyncio.wait_for({call}, 9)")),
            "set:5 / set:5 / n/a",
        ),
        (
            "wait_for with none",
            py(&format!("    return await asyncio.wait_for({call}, None)")),
            "set:5 / none / n/a",
        ),
        (
            "a timeout block",
            py(&format!(
                "    async with asyncio.timeout(9):\n        return await {call}"
            )),
            "set:6 / set:5 / n/a",
        ),
        (
            "a helper by its name",
            py(&format!("    return await with_deadline({call})")),
            "set:5 / open / n/a",
        ),
        (
            "another helper",
            py(&format!("    return parse(await {call})")),
            "set:5 / none / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/ask.py", &cases);
}

/// The AI SDK sets no limit itself, and Node's own request function may end a long request. The
/// code alone does not say, so it is open and never a finding.
#[test]
fn the_ai_sdk_with_no_timeout_is_open() {
    let ts = |options: &str| {
        format!("import {{ streamText }} from \"ai\";\nimport {{ openai }} from \"@ai-sdk/openai\";\nexport const ask = (q, req) => streamText({{ model: openai(\"gpt-4o\"), prompt: q, maxOutputTokens: 5{options} }});\n")
    };
    let cases = [
        ("none", ts(""), "set:3 / open / library"),
        (
            "milliseconds",
            ts(", timeout: 9000"),
            "set:3 / set:3 / library",
        ),
        (
            "per step",
            ts(", timeout: { stepMs: 9000 }"),
            "set:3 / set:3 / library",
        ),
        (
            "a limit on tools only",
            ts(", timeout: { toolMs: 9000 }"),
            "set:3 / open / library",
        ),
        (
            "a timed signal",
            ts(", abortSignal: AbortSignal.timeout(9000)"),
            "set:3 / set:3 / library",
        ),
        (
            "any of two signals",
            ts(", abortSignal: AbortSignal.any([req.signal, AbortSignal.timeout(9000)])"),
            "set:3 / set:3 / library",
        ),
        (
            "the visitor's signal",
            ts(", abortSignal: req.signal"),
            "set:3 / open / library",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

#[test]
fn common_ways_to_write_a_setting_are_read() {
    let cases = [
        ("a plus sign that makes a number", "import OpenAI from \"openai\";\nconst openai = new OpenAI({ timeout: +process.env.LIMIT! });\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 });\n", "set:3 / set:2 / n/a"),
        ("frozen settings", "import OpenAI from \"openai\";\nconst LIMITS = Object.freeze({ max_tokens: 5 });\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], ...LIMITS });\n", "set:2 / library / n/a"),
        ("a copy of the client in a name", "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nconst quick = openai.withOptions({ timeout: 5000 });\nexport const ask = () => quick.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 });\n", "set:4 / set:3 / n/a"),
        ("a copy that sets something else", "import OpenAI from \"openai\";\nconst openai = new OpenAI({ timeout: 9000 });\nconst patient = openai.withOptions({ maxRetries: 9 });\nexport const ask = () => patient.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 });\n", "set:4 / set:2 / n/a"),
    ];
    table("src/ask.ts", &cases);
}

/// `None` turns a library's own time limit off only where its page says so.
#[test]
fn none_turns_a_limit_off_only_where_the_library_says_so() {
    table(
        "app/ask.py",
        &[
            (
                "mistral keeps its five minutes",
                "from mistralai import Mistral\nclient = Mistral(timeout_ms=None)\ndef ask(q):\n    return client.chat.complete(model=\"mistral-small\", messages=[], max_tokens=5, timeout_ms=None)\n",
                "set:4 / library / n/a",
            ),
            (
                "anthropic turns it off",
                "from anthropic import Anthropic\nclient = Anthropic(timeout=None)\ndef ask(q):\n    return client.messages.create(model=\"claude-opus-4-1\", max_tokens=5, messages=[])\n",
                "set:4 / off:2 / n/a",
            ),
            (
                "langchain for mistral does not say",
                "from langchain_mistralai import ChatMistralAI\nllm = ChatMistralAI(model=\"mistral-small\", max_tokens=5, timeout=None)\n",
                "set:2 / open / n/a",
            ),
            (
                "aiohttp says so for a value of its class",
                "import aiohttp\nasync def ask(q):\n    async with aiohttp.ClientSession(timeout=aiohttp.ClientTimeout(total=None)) as session:\n        return await session.post(\"https://api.openai.com/v1/chat/completions\", json={\"model\": \"gpt-4o\", \"messages\": [], \"max_tokens\": 5})\n",
                "set:4 / off:3 / n/a",
            ),
            (
                "aiohttp does not say it for a bare none",
                "import aiohttp\nasync def ask(q):\n    async with aiohttp.ClientSession(timeout=None) as session:\n        return await session.post(\"https://api.openai.com/v1/chat/completions\", json={\"model\": \"gpt-4o\", \"messages\": [], \"max_tokens\": 5})\n",
                "set:4 / open / n/a",
            ),
        ],
    );
    // A number the OpenAI library does not document as "none".
    assert_eq!(
        one(
            "src/ask.ts",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI({ timeout: Infinity });\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 });\n"
        ),
        "set:3 / open / n/a"
    );
}
