//! Libraries whose entry is the object that holds the model: LangChain and LlamaIndex.

use super::{one_of, table};

#[test]
fn langchain_in_javascript() {
    let ts = |options: &str| {
        format!("import {{ ChatOpenAI }} from \"@langchain/openai\";\nconst llm = new ChatOpenAI({{ model: \"gpt-4o\"{options} }});\nexport const ask = (q) => llm.invoke(q);\n")
    };
    let cases = [
        ("none", ts(""), "none / library / n/a"),
        ("set", ts(", maxTokens: 500"), "set:2 / library / n/a"),
        ("no limit by its own value", ts(", maxTokens: -1"), "off:2 / library / n/a"),
        ("a time limit", ts(", maxTokens: 5, timeout: 9000"), "set:2 / set:2 / n/a"),
        ("bound later", "import { ChatOpenAI } from \"@langchain/openai\";\nconst llm = new ChatOpenAI({ model: \"gpt-4o\" });\nexport const ask = (q) => llm.withConfig({ maxTokens: 500 }).invoke(q);\n".to_string(), "open / library / n/a"),
        ("anthropic fills one in", "import { ChatAnthropic } from \"@langchain/anthropic\";\nconst llm = new ChatAnthropic({ model: \"claude-opus-4-1\" });\n".to_string(), "open / library / n/a"),
        ("embeddings", "import { OpenAIEmbeddings } from \"@langchain/openai\";\nconst e = new OpenAIEmbeddings({ model: \"text-embedding-3-small\" });\n".to_string(), "n/a / open / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/llm.ts", &cases);
}

#[test]
fn a_limit_another_file_binds_leaves_the_model_object_open() {
    assert_eq!(
        one_of(&[
            (
                "src/llm.ts",
                "import { ChatOpenAI } from \"@langchain/openai\";\nexport const llm = new ChatOpenAI({ model: \"gpt-4o\" });\n"
            ),
            (
                "src/ask.ts",
                "import { llm } from \"./llm\";\nexport const ask = (q) => llm.bind({ maxTokens: 500 }).invoke(q);\n"
            ),
        ]),
        "open / library / n/a"
    );
}

/// LangChain's Python wrappers hand `None` to the SDK, which turns its ten minutes off. Streams
/// read with `async` have a limit of their own, so only a file whose calls are all plain ones
/// settles it.
#[test]
fn langchain_in_python_hands_none_to_the_sdk() {
    let py = |args: &str, call: &str| {
        format!("from langchain_openai import ChatOpenAI\nllm = ChatOpenAI(model=\"gpt-4o\", max_tokens=5{args})\ndef ask(q):\n    return {call}\n")
    };
    let cases = [
        (
            "a plain call",
            py("", "llm.invoke(q)"),
            "set:2 / none / n/a",
        ),
        (
            "set",
            py(", timeout=30", "llm.invoke(q)"),
            "set:2 / set:2 / n/a",
        ),
        (
            "set by its other name",
            py(", request_timeout=30", "llm.invoke(q)"),
            "set:2 / set:2 / n/a",
        ),
        (
            "an async stream",
            py("", "llm.astream(q)"),
            "set:2 / open / n/a",
        ),
        ("used in another file", py("", "llm"), "set:2 / open / n/a"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/llm.py", &cases);
}

#[test]
fn llama_index_sets_some_limits_itself() {
    table(
        "app/llm.py",
        &[
            (
                "openai",
                "from llama_index.llms.openai import OpenAI\nllm = OpenAI(model=\"gpt-4o\")\n",
                "none / library / n/a",
            ),
            (
                "anthropic",
                "from llama_index.llms.anthropic import Anthropic\nllm = Anthropic(model=\"claude-opus-4-1\")\n",
                "library / none / n/a",
            ),
            (
                "not read",
                "from llama_index.llms.google_genai import GoogleGenAI\nllm = GoogleGenAI(model=\"gemini-2.0-flash\")\n",
                "open / open / n/a",
            ),
        ],
    );
}

/// A limit bound under any spelling of the key leaves the object open.
#[test]
fn a_limit_bound_under_another_spelling_is_seen() {
    for key in ["max_tokens", "maxTokens", "maxOutputTokens"] {
        assert_eq!(
            one_of(&[(
                "src/llm.ts",
                format!("import {{ ChatOpenAI }} from \"@langchain/openai\";\nexport const llm = new ChatOpenAI({{ model: \"gpt-4o\" }}).bind({{ {key}: 5 }});\n").as_str()
            )]),
            "open / library / n/a",
            "{key}"
        );
    }
}
