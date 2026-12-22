//! The limit on the length of the answer.

use super::{all, one, one_of, openai_py, openai_ts, sites, table};

#[test]
fn a_call_with_no_cap_has_none_and_every_way_to_set_one_is_read() {
    let ts = |options: &str| {
        openai_ts(&format!(
            "  return openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], {options} }});"
        ))
    };
    let cases = [
        ("no cap", ts(""), "none / library / n/a"),
        (
            "on the call",
            ts("max_completion_tokens: 500"),
            "set:4 / library / n/a",
        ),
        (
            "the older key",
            ts("max_tokens: 500"),
            "set:4 / library / n/a",
        ),
        (
            "a quoted key",
            ts("\"max_tokens\": 500"),
            "set:4 / library / n/a",
        ),
        (
            "arithmetic",
            ts("max_tokens: 2 * 1024"),
            "set:4 / library / n/a",
        ),
        (
            "from the environment",
            ts("max_tokens: Number(process.env.MAX_ANSWER)"),
            "set:4 / library / n/a",
        ),
        (
            "environment with a default",
            ts("max_tokens: Number(process.env.MAX_ANSWER ?? 800)"),
            "set:4 / library / n/a",
        ),
        (
            "capped by a function",
            ts("max_tokens: Math.min(q.length, 900)"),
            "set:4 / library / n/a",
        ),
        (
            "turned off with undefined",
            ts("max_tokens: undefined"),
            "off:4 / library / n/a",
        ),
        (
            "turned off with null",
            ts("max_tokens: null"),
            "off:4 / library / n/a",
        ),
        (
            "only sometimes",
            ts("max_tokens: q ? 500 : undefined"),
            "open / library / n/a",
        ),
        (
            "a name nobody declares",
            ts("max_tokens: LIMIT"),
            "open / library / n/a",
        ),
        (
            "another object spread last",
            ts("max_tokens: 500, ...extra"),
            "open / library / n/a",
        ),
        (
            "another object and no key",
            ts("...extra"),
            "open / library / n/a",
        ),
        ("a computed key", ts("[key]: 500"), "open / library / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

#[test]
fn a_cap_in_a_constant_a_shared_object_or_a_parameter_is_followed() {
    table(
        "src/ask.ts",
        &[
            (
                "a constant",
                "import OpenAI from \"openai\";\nconst MAX = 700;\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: MAX });\n",
                "set:4 / library / n/a",
            ),
            (
                "an imported constant",
                "import OpenAI from \"openai\";\nimport { MAX } from \"./limits\";\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: MAX });\n",
                "set:4 / library / n/a",
            ),
            (
                "shared settings spread into the call",
                "import OpenAI from \"openai\";\nconst LIMITS = { max_tokens: 700 };\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], ...LIMITS });\n",
                "set:2 / library / n/a",
            ),
            (
                "shared settings with no cap",
                "import OpenAI from \"openai\";\nconst STYLE = { temperature: 0 };\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], ...STYLE });\n",
                "none / library / n/a",
            ),
            (
                "the request in a constant",
                "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = () => {\n  const request = { model: \"gpt-4o\", messages: [], max_tokens: 700 };\n  return openai.chat.completions.create(request);\n};\n",
                "set:4 / library / n/a",
            ),
            (
                "the request changed after it is made",
                "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = (short) => {\n  const request = { model: \"gpt-4o\", messages: [] };\n  if (short) request.max_tokens = 700;\n  return openai.chat.completions.create(request);\n};\n",
                "open / library / n/a",
            ),
            (
                "the request handed to a function that may change it",
                "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = () => {\n  const request = { model: \"gpt-4o\", messages: [] };\n  addLimits(request);\n  return openai.chat.completions.create(request);\n};\n",
                "open / library / n/a",
            ),
            (
                "a parameter with a default",
                "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = (q: string, max = 600) => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: max });\n",
                "set:3 / library / n/a",
            ),
            (
                "a parameter the caller fills",
                "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = (q: string, max?: number) => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: max });\n",
                "open / library / n/a",
            ),
            (
                "settings a caller fills",
                "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = (opts) => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: opts.max });\n",
                "open / library / n/a",
            ),
            (
                "a settings object that is read",
                "import OpenAI from \"openai\";\nimport { settings } from \"./settings\";\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: settings.maxAnswer });\n",
                "set:4 / library / n/a",
            ),
        ],
    );
}

#[test]
fn each_request_shape_of_openai_has_its_own_key() {
    let ts = |call: &str| openai_ts(&format!("  return openai.{call};"));
    let cases = [
        (
            "responses, none",
            ts("responses.create({ model: \"gpt-4o\", input: q })"),
            "none / library / n/a",
        ),
        (
            "responses, set",
            ts("responses.create({ model: \"gpt-4o\", input: q, max_output_tokens: 900 })"),
            "set:4 / library / n/a",
        ),
        (
            "responses do not read the chat key",
            ts("responses.create({ model: \"gpt-4o\", input: q, max_tokens: 900 })"),
            "none / library / n/a",
        ),
        (
            "embeddings write no answer",
            ts("embeddings.create({ model: \"text-embedding-3-small\", input: q })"),
            "n/a / library / n/a",
        ),
        (
            "images write no text",
            ts("images.generate({ model: \"gpt-image-1\", prompt: q })"),
            "n/a / library / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

#[test]
fn python_reads_keywords_dicts_and_settings() {
    let py = |args: &str| {
        openai_py(&format!(
            "    return client.chat.completions.create(model=\"gpt-4o\", messages=[]{args})"
        ))
    };
    let cases = [
        ("no cap", py(""), "none / library / n/a"),
        ("on the call", py(", max_tokens=500"), "set:4 / library / n/a"),
        ("the newer key", py(", max_completion_tokens=500"), "set:4 / library / n/a"),
        ("turned off", py(", max_tokens=None"), "off:4 / library / n/a"),
        ("from the environment", py(", max_tokens=int(os.getenv(\"MAX_ANSWER\", \"500\"))"), "set:4 / library / n/a"),
        ("from settings", "from openai import OpenAI\nfrom app.settings import settings\nclient = OpenAI()\ndef ask(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=settings.max_answer)\n".to_string(), "set:5 / library / n/a"),
        ("a parameter with a default", "from openai import OpenAI\nclient = OpenAI()\ndef ask(q, limit: int = 400):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=limit)\n".to_string(), "set:4 / library / n/a"),
        ("a parameter whose default is none", "from openai import OpenAI\nclient = OpenAI()\ndef ask(q, limit=None):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=limit)\n".to_string(), "open / library / n/a"),
        ("keywords from a shared dict", "from openai import OpenAI\nLIMITS = {\"max_tokens\": 500}\nclient = OpenAI()\ndef ask(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], **LIMITS)\n".to_string(), "set:2 / library / n/a"),
        ("keywords from the caller", "from openai import OpenAI\nclient = OpenAI()\ndef ask(q, **kwargs):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], **kwargs)\n".to_string(), "open / open / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/ask.py", &cases);
}

/// Anthropic refuses a request with no `max_tokens`, so a call that shows none is not a call
/// with no limit: where it gets one is not shown.
#[test]
fn anthropic_requires_the_cap_so_a_missing_one_is_open() {
    table(
        "src/ask.ts",
        &[
            (
                "set",
                "import Anthropic from \"@anthropic-ai/sdk\";\nconst client = new Anthropic();\nexport const ask = () => client.messages.create({ model: \"claude-opus-4-1\", max_tokens: 1024, messages: [] });\n",
                "set:3 / library / n/a",
            ),
            (
                "not shown",
                "import Anthropic from \"@anthropic-ai/sdk\";\nconst client = new Anthropic();\nexport const ask = () => client.messages.create({ model: \"claude-opus-4-1\", messages: [] });\n",
                "open / library / n/a",
            ),
        ],
    );
}

#[test]
fn google_and_mistral_keep_the_cap_in_their_own_places() {
    let js = |options: &str| {
        format!("import {{ GoogleGenAI }} from \"@google/genai\";\nconst ai = new GoogleGenAI({{ apiKey: process.env.KEY, httpOptions: {{ timeout: 20000 }} }});\nexport const ask = (q) => ai.models.generateContent({{ model: \"gemini-2.0-flash\", contents: q{options} }});\n")
    };
    let cases = [
        ("no config", js(""), "none / set:2 / n/a"),
        ("config with no cap", js(", config: { temperature: 0 }"), "none / set:2 / n/a"),
        ("config with a cap", js(", config: { maxOutputTokens: 800 }"), "set:3 / set:2 / n/a"),
        ("a config built elsewhere", js(", config: makeConfig()"), "open / open / n/a"),
        ("mistral, none", "import { Mistral } from \"@mistralai/mistralai\";\nconst m = new Mistral();\nexport const ask = () => m.chat.complete({ model: \"mistral-small\", messages: [] });\n".to_string(), "none / library / n/a"),
        ("mistral, set", "import { Mistral } from \"@mistralai/mistralai\";\nconst m = new Mistral();\nexport const ask = () => m.chat.complete({ model: \"mistral-small\", messages: [], maxTokens: 800 });\n".to_string(), "set:3 / library / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
    let py = |config: &str| {
        format!("from google import genai\nfrom google.genai import types\nclient = genai.Client(http_options=types.HttpOptions(timeout=20000))\ndef ask(q):\n    return client.models.generate_content(model=\"gemini-2.0-flash\", contents=q{config})\n")
    };
    let cases = [
        ("no config", py(""), "none / set:3 / n/a"),
        (
            "a config class",
            py(", config=types.GenerateContentConfig(max_output_tokens=800)"),
            "set:5 / set:3 / n/a",
        ),
        (
            "a config class with no cap",
            py(", config=types.GenerateContentConfig(temperature=0)"),
            "none / set:3 / n/a",
        ),
        (
            "a config dict",
            py(", config={\"max_output_tokens\": 800}"),
            "set:5 / set:3 / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/ask.py", &cases);
}

/// The Vercel AI SDK: the key was renamed in version 5, and what holds with no key depends on the
/// provider package.
#[test]
fn the_ai_sdk_depends_on_the_provider() {
    let ts = |model: &str, options: &str| {
        format!("import {{ generateText, wrapLanguageModel }} from \"ai\";\nimport {{ openai }} from \"@ai-sdk/openai\";\nimport {{ anthropic }} from \"@ai-sdk/anthropic\";\nexport const ask = (q) => generateText({{ model: {model}, prompt: q, timeout: 20000{options} }});\n")
    };
    let cases = [
        (
            "openai, none",
            ts("openai(\"gpt-4o\")", ""),
            "none / set:4 / library",
        ),
        (
            "openai, set",
            ts("openai(\"gpt-4o\")", ", maxOutputTokens: 500"),
            "set:4 / set:4 / library",
        ),
        (
            "the version 4 key",
            ts("openai(\"gpt-4o\")", ", maxTokens: 500"),
            "set:4 / set:4 / library",
        ),
        (
            "anthropic fills one in",
            ts("anthropic(\"claude-opus-4-1\")", ""),
            "open / set:4 / library",
        ),
        (
            "a gateway string",
            ts("\"openai/gpt-4o\"", ""),
            "open / set:4 / library",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
    // Middleware may set it. The map lists the wrapper too, which sends no request.
    let wrapped = "wrapLanguageModel({ model: openai(\"gpt-4o\"), middleware: defaults })";
    assert_eq!(
        all("src/ask.ts", &ts(wrapped, "")),
        ["open / set:4 / library", "n/a / n/a / n/a"]
    );
}

/// A client pointed at an address of its own may reach a gateway that sets the limits, and one
/// that sends its requests through code of its own may add them there.
#[test]
fn a_gateway_or_a_request_hook_leaves_a_missing_cap_open() {
    let ts = |client: &str| {
        format!("import OpenAI from \"openai\";\nconst openai = new OpenAI({client});\nexport const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [] }});\n")
    };
    let cases = [
        (
            "its own address",
            ts("{ baseURL: process.env.LLM_GATEWAY }"),
            "open / library / n/a",
        ),
        (
            "the provider's address",
            ts("{ baseURL: \"https://api.openai.com/v1\" }"),
            "none / library / n/a",
        ),
        (
            "its own fetch",
            ts("{ fetch: limitedFetch }"),
            "open / library / n/a",
        ),
        (
            "an api key only",
            ts("{ apiKey: process.env.KEY }"),
            "none / library / n/a",
        ),
        (
            "settings from elsewhere",
            ts("settings"),
            "open / open / n/a",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/ask.ts", &cases);
}

/// One file, two correct ways and one call with none: only that one is without a limit.
#[test]
fn a_file_that_mixes_two_correct_ways_keeps_each_call_apart() {
    let source = "import OpenAI from \"openai\";\nconst LIMITS = { max_tokens: 700 };\nconst openai = new OpenAI();\nexport const a = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 300 });\nexport const b = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], ...LIMITS });\nexport const c = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n";
    assert_eq!(
        all("src/ask.ts", source),
        [
            "set:4 / library / n/a",
            "set:2 / library / n/a",
            "none / library / n/a"
        ]
    );
}

/// A reason never repeats the client's own code, so a key pasted next to a limit stays out.
#[test]
fn a_reason_never_copies_a_value_from_the_code() {
    let secret = "sk-live-4f9a8b7c6d5e4f3a2b1c";
    let source = format!("import OpenAI from \"openai\";\nconst openai = new OpenAI({{ apiKey: \"{secret}\", timeout: pick(\"{secret}\") }});\nexport const ask = (o) => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], max_tokens: o[\"{secret}\"] }}, {{ timeout: \"{secret}\" }});\n");
    let found = sites(&[("src/ask.ts", source.as_str())]);
    let text = serde_json::to_string(&found[0].limits).unwrap();
    assert!(!text.contains("sk-live"), "{text}");
    assert_eq!(one("src/ask.ts", &source), "open / open / n/a");
}

/// The method is not in the table, so the map does not know what kind of call it is.
#[test]
fn a_call_of_an_unknown_kind_is_open_on_every_limit() {
    assert_eq!(
        one_of(&[(
            "src/ask.ts",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = () => openai.acme.next({ model: \"gpt-4o\" });\n"
        )]),
        "open / library / open"
    );
}

/// A limit an object keeps: set once in its class, with a default or from a number.
#[test]
fn a_cap_held_on_the_object_is_followed_to_where_it_is_set() {
    let py = |init: &str, value: &str| {
        format!("from openai import OpenAI\nclient = OpenAI()\nclass Bot:\n    def __init__(self{init}):\n        self.limit = {value}\n    def ask(self, q):\n        return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=self.limit)\n")
    };
    let cases = [
        (
            "a default",
            py(", limit=1024", "limit"),
            "set:7 / library / n/a",
        ),
        ("a number", py("", "900"), "set:7 / library / n/a"),
        (
            "the caller's",
            py(", limit", "limit"),
            "open / library / n/a",
        ),
        ("none", py(", limit=None", "limit"), "open / library / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/bot.py", &cases);
    assert_eq!(
        one(
            "src/bot.ts",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport class Bot {\n  private limit = 900;\n  ask() {\n    return openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: this.limit });\n  }\n}\n"
        ),
        "set:6 / library / n/a"
    );
}

/// "No value" means no limit only where the library then has none. Where it fills one in, or the
/// provider asks for one, it leaves the question open.
#[test]
fn no_value_is_no_limit_only_where_the_library_has_none() {
    let cases = [
        ("langchain fills it in", "import { ChatAnthropic } from \"@langchain/anthropic\";\nconst llm = new ChatAnthropic({ model: \"claude-opus-4-1\", maxTokens: undefined });\n", "open / library / n/a"),
        ("the claude api asks for it", "import Anthropic from \"@anthropic-ai/sdk\";\nconst client = new Anthropic();\nexport const ask = () => client.messages.create({ model: \"claude-opus-4-1\", max_tokens: undefined, messages: [] });\n", "open / library / n/a"),
        ("a provider that was not read", "export const ask = () => fetch(\"https://api.groq.com/openai/v1/chat/completions\", { method: \"POST\", body: JSON.stringify({ model: \"llama\", messages: [], max_tokens: null }) });\n", "open / open / n/a"),
        ("openai has none then", "import { ChatOpenAI } from \"@langchain/openai\";\nconst llm = new ChatOpenAI({ model: \"gpt-4o\", maxTokens: undefined });\n", "off:2 / library / n/a"),
    ];
    table("src/ask.ts", &cases);
    table(
        "app/llm.py",
        &[(
            "llama index has its own",
            "from llama_index.llms.anthropic import Anthropic\nllm = Anthropic(model=\"claude-opus-4-1\", max_tokens=None, timeout=30)\n",
            "open / set:2 / n/a",
        )],
    );
}
