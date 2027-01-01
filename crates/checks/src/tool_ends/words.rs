//! The words each library uses for a tool call, in one table. A reader asks here and knows no
//! library itself, so another one is an entry more.
//!
//! Read on 2026-12-24 in the packages: `openai` 7.82.1 and 3.76.1, `@anthropic-ai/sdk` 1.25.0 and
//! `anthropic` 2.25.0. Which of Anthropic's own tools run in the app:
//! <https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-reference>.

/// How one library gives a tool call to the code.
pub(super) struct Library {
    /// The `type` of an item that is a tool call.
    types: &'static [&'static str],
    /// The `type` of the item that answers one.
    answers: &'static [&'static str],
    /// The key of a list of tool calls.
    list: Option<&'static str>,
    /// The key of the part that holds the name and the arguments.
    inner: Option<&'static str>,
    /// The arguments as an object.
    object: &'static [&'static str],
    /// The arguments as the text the model wrote.
    text: &'static [&'static str],
    /// The types of a tool call.
    classes: &'static [&'static str],
}

const LIBRARIES: &[Library] = &[
    // OpenAI, chat completions.
    Library {
        types: &[],
        answers: &[],
        list: Some("tool_calls"),
        inner: Some("function"),
        object: &["parsed_arguments"],
        text: &["arguments"],
        classes: &[
            "ChatCompletionMessageToolCall",
            "ChatCompletionMessageFunctionToolCall",
            "ChatCompletionMessageToolCallUnion",
            "ParsedFunctionToolCall",
        ],
    },
    // OpenAI, responses.
    Library {
        types: &["function_call", "custom_tool_call"],
        answers: &["function_call_output", "custom_tool_call_output"],
        list: None,
        inner: None,
        object: &["parsed_arguments"],
        text: &["arguments"],
        classes: &[
            "ResponseFunctionToolCall",
            "ParsedResponseFunctionToolCall",
            "ResponseCustomToolCall",
        ],
    },
    // Anthropic.
    Library {
        types: &["tool_use"],
        answers: &["tool_result"],
        list: None,
        inner: None,
        object: &["input"],
        text: &[],
        classes: &["ToolUseBlock", "BetaToolUseBlock", "ToolUseBlockParam"],
    },
    // LangChain: `ToolCall` of `langchain-core` 1.9.8 (`messages/tool.py`) and `@langchain/core`
    // 1.5.7 (`dist/messages/tool.d.ts`), in the list `tool_calls` of a message.
    Library {
        types: &[],
        answers: &[],
        list: Some("tool_calls"),
        inner: None,
        object: &["args"],
        text: &[],
        classes: &[],
    },
];

/// A part of a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Name,
    /// The part that holds the name and the arguments.
    Inner,
    /// The arguments as an object.
    Object,
    /// The arguments as text.
    Text,
}

/// The part of a tool call that stands under `key`.
pub(super) fn part(key: &str) -> Option<Part> {
    let any = |is: &dyn Fn(&Library) -> bool| LIBRARIES.iter().any(is);
    if key == "name" {
        Some(Part::Name)
    } else if any(&|l| l.inner == Some(key)) {
        Some(Part::Inner)
    } else if any(&|l| l.object.contains(&key)) {
        Some(Part::Object)
    } else if any(&|l| l.text.contains(&key)) {
        Some(Part::Text)
    } else {
        None
    }
}

/// Whether the `type` of an item says that it is a tool call.
pub(super) fn is_call_type(word: &str) -> bool {
    LIBRARIES.iter().any(|l| l.types.contains(&word))
}

/// Whether what a parameter says it takes is a text and nothing else: `str | None`, `string`.
pub(super) fn is_text_type(written: &str) -> bool {
    let mut kinds = written.split('|').map(str::trim);
    let is_text = |kind| matches!(kind, "str" | "string");
    kinds.clone().any(is_text)
        && kinds.all(|kind| is_text(kind) || matches!(kind, "None" | "null" | "undefined"))
}

/// Whether the `type` of an item says that it answers a tool call.
pub(super) fn is_answer_type(word: &str) -> bool {
    LIBRARIES.iter().any(|l| l.answers.contains(&word))
}

/// Whether tool calls stand under `key`.
pub(super) fn is_list(key: &str) -> bool {
    LIBRARIES.iter().any(|l| l.list == Some(key))
}

/// Whether a type or a class of this name is a tool call.
pub(super) fn is_call_class(name: &str) -> bool {
    LIBRARIES.iter().any(|l| l.classes.contains(&name))
}

/// Whether code may handle tool calls: it has a word of one of the libraries.
pub(super) fn may_handle_calls(source: &str) -> bool {
    LIBRARIES.iter().any(|l| {
        let words = l.types.iter().chain(&l.list).chain(l.classes);
        words.into_iter().any(|word| source.contains(word))
    })
}

/// Who runs a tool whose name and fields the provider sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OfProvider {
    /// The provider runs it.
    There,
    /// Code of the app does.
    Here,
    /// A type this table does not know.
    NotKnown,
}

/// Anthropic's own tools have a type with a date: `bash_20250124`. `None` for any other type.
pub(super) fn of_provider(kind: &str) -> Option<OfProvider> {
    let (name, date) = kind.rsplit_once('_')?;
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(match name {
        "web_search"
        | "web_fetch"
        | "code_execution"
        | "advisor"
        | "tool_search_tool_regex"
        | "tool_search_tool_bm25" => OfProvider::There,
        "bash" | "text_editor" | "computer" | "memory" | "wait" => OfProvider::Here,
        _ => OfProvider::NotKnown,
    })
}

/// Packages that describe or run tools in a way no reader takes. One that is not listed is named
/// once a call gives it `tools`.
const NOT_READ: &[&str] = &[
    "@langchain",
    "langchain",
    "langchain_core",
    "langchain_community",
    "langgraph",
    "@modelcontextprotocol",
    "mcp",
    "fastmcp",
    "@google/genai",
    "@google/generative-ai",
    "google.genai",
    "google.generativeai",
    "@aws-sdk/client-bedrock-runtime",
    "agents",
    "pydantic_ai",
    "llama_index",
    "llamaindex",
    "crewai",
    "@mastra",
    "@copilotkit",
    "@tanstack/ai",
    "@assistant-ui",
];

/// The package behind the module `path`, when its tools are not read: `@langchain/core` for
/// `@langchain/core/tools`, `google.genai` for `google.genai.types`.
pub(super) fn not_read(path: &str) -> Option<&str> {
    let ends = |rest: &str| rest.is_empty() || rest.starts_with(['/', '.']);
    let known = NOT_READ
        .iter()
        .find(|known| path.strip_prefix(*known).is_some_and(ends))?;
    Some(package(path, known.len()))
}

/// The name of a package in the path of one of its modules. The first `from` bytes are part of it.
pub(super) fn package(path: &str, from: usize) -> &str {
    let is_scope = path.starts_with('@') && !path[..from].contains('/');
    let mut ends = path.match_indices(['/', '.']).map(|(at, _)| at);
    let end = if is_scope {
        ends.nth(1)
    } else {
        ends.find(|at| *at >= from)
    };
    &path[..end.unwrap_or(path.len())]
}

/// Packages that describe, keep, show or test values and ask no model. Their `tools` is a field like
/// any other: `z.object({ tools: z.array(z.string()) })`.
const ASKS_NO_MODEL: &[&str] = &[
    // What a value must look like.
    "zod",
    "@hono/zod-openapi",
    "valibot",
    "yup",
    "joi",
    "typebox",
    "@sinclair/typebox",
    "superstruct",
    "arktype",
    "effect",
    "pydantic",
    "pydantic_settings",
    "dataclasses",
    "attrs",
    "attr",
    "marshmallow",
    // Databases.
    "drizzle-orm",
    "mongoose",
    "@prisma/client",
    "sqlalchemy",
    "sqlmodel",
    "django",
    // Pages and what they keep.
    "react",
    "react-dom",
    "preact",
    "solid-js",
    "vue",
    "svelte",
    "zustand",
    "jotai",
    "nuqs",
    "@stylexjs/stylex",
    "jinja2",
    // Answers of a server.
    "next",
    "express",
    "fastify",
    "hono",
    "flask",
    "fastapi",
    "starlette",
    // Tests and logs.
    "vitest",
    "jest",
    "@jest/globals",
    "msw",
    "pytest",
    "unittest",
    "logging",
    "structlog",
    "loguru",
    "types",
];

/// Whether a call of this package gives no tools to a model, whatever its arguments are called.
pub(super) fn asks_no_model(package: &str) -> bool {
    ASKS_NO_MODEL.contains(&package)
}

/// Whether the keys beside `tools` are those of a question to a model.
pub(super) fn is_of_a_question(key: &str) -> bool {
    matches!(
        key,
        "model" | "messages" | "instructions" | "prompt" | "system" | "systemPrompt"
    )
}

/// Whether a file that uses a package no reader takes may describe or run tools with it. Such
/// packages do much else, and what a server registers by its name is read.
pub(super) fn may_hold_tools(library: &str, text: &str) -> bool {
    let ways: &[&str] = match library {
        l if l.starts_with("@modelcontextprotocol") => &[".callTool", ".listTools"],
        // The other functions of these make no tool, or make one in a form that is read.
        l if l.starts_with("@copilotkit") => &["useFrontendTools(", "useRenderTool("],
        l if l.starts_with("@tanstack") => &["toolDefinition("],
        l if l.starts_with("@assistant-ui") => &["makeAssistantTool(", "useAssistantTool("],
        _ => &["tool", "Tool"],
    };
    ways.iter().any(|way| text.contains(way))
}

/// Whether a package is one of the SDKs that are read, by the path of a module.
pub(super) fn is_sdk(path: &str) -> bool {
    let package = package(path, 0);
    matches!(package, "openai" | "anthropic" | "@anthropic-ai/sdk")
        || package.starts_with("@openai/agents")
        || gives_by_name(package)
}

/// Whether a package takes the tools of a model as an object, each under its name.
pub(super) fn gives_by_name(path: &str) -> bool {
    let package = package(path, 0);
    package == "ai" || package.starts_with("@ai-sdk/")
}

/// Whether what code gives back says that a call was refused: `{ error: "body is required" }`.
pub(super) fn says_refused(answer: &str) -> bool {
    let answer = answer.to_lowercase();
    let words = ["error", "required", "missing", "invalid", "must "];
    words.into_iter().any(|word| answer.contains(word))
}

/// Whether what code gives back says that it knows no such tool: `Unknown tool: ${name}`.
pub(super) fn says_unknown(answer: &str) -> bool {
    let mut lower = answer.to_lowercase();
    lower.retain(|c| !matches!(c, ' ' | '"' | '\'' | '_' | '\n' | '\t'));
    // `isError: false` says the opposite.
    for no in ["false", "null", "none", "undefined"] {
        for is in [":", "=", ""] {
            lower = lower.replace(&format!("error{is}{no}"), "");
        }
    }
    let words = [
        "unknown",
        "notfound",
        "nosuch",
        "unsupported",
        "notsupported",
        "unrecognized",
        "unrecognised",
        "notexist",
        "notimplemented",
        "notavailable",
        "unhandled",
    ];
    words.into_iter().any(|word| lower.contains(word)) || says_refused(&lower)
}

/// Whether only a text has this method.
pub(super) fn is_text_method(method: &str) -> bool {
    let methods = [
        "trim",
        "trimStart",
        "trimEnd",
        "slice",
        "substring",
        "substr",
        "replace",
        "replaceAll",
        "match",
        "matchAll",
        "search",
        "startsWith",
        "endsWith",
        "charAt",
        "toLowerCase",
        "toUpperCase",
        "strip",
        "lstrip",
        "rstrip",
        "find",
        "rfind",
        "startswith",
        "endswith",
        "removeprefix",
        "removesuffix",
        "lower",
        "upper",
    ];
    methods.contains(&method)
}

/// Whether what this method gives back for the arguments as the model wrote them still holds them.
pub(super) fn keeps_text(method: &str) -> bool {
    const ASK: &[&str] = &[
        "search",
        "startsWith",
        "endsWith",
        "find",
        "rfind",
        "startswith",
        "endswith",
    ];
    is_text_method(method) && !ASK.contains(&method) || method == "group"
}

/// Whether what is looked for in the arguments as the model wrote them is a field: `"title"` in
/// its quotes.
pub(super) fn names_a_field(pattern: &str) -> bool {
    let text = pattern.trim_start_matches(['r', 'f', 'b']);
    let quote = text.chars().next().unwrap_or(' ');
    let is_text = matches!(quote, '"' | '\'' | '`');
    let inner = match is_text {
        true => text.trim_start_matches(quote).trim_end_matches(quote),
        false => text,
    };
    // `raw.replace("ident", "id")` renames a field.
    let is_word = !inner.is_empty() && inner.chars().all(|c| c.is_alphanumeric() || c == '_');
    let mut parts = inner.split('"').skip(1);
    (is_text && is_word && inner != "json")
        || parts.any(|part| part.chars().next().is_some_and(char::is_alphabetic))
}

/// Whether a function reads JSON out of a text, by its name: `JSON.parse`, `safeJsonParse`,
/// `json.loads`.
pub(super) fn is_parsing(callee: &str) -> bool {
    let name = callee.to_lowercase();
    name.contains("json")
        && ["parse", "load", "decode"]
            .iter()
            .any(|word| name.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_is_named_without_its_modules() {
        for (path, name) in [
            ("mcp", Some("mcp")),
            ("ai", None),
            ("airtable", None),
            ("@langchain/core/tools", Some("@langchain/core")),
            ("langchain_core.tools", Some("langchain_core")),
            ("google.genai.types", Some("google.genai")),
            ("google.cloud", None),
            ("mcp.server.lowlevel", Some("mcp")),
        ] {
            assert_eq!(not_read(path), name, "{path}");
        }
        assert!(
            is_sdk("openai/helpers/zod")
                && is_sdk("@anthropic-ai/sdk")
                && is_sdk("@openai/agents/realtime")
                && is_sdk("ai")
                && !gives_by_name("openai")
                && !is_sdk("airtable")
        );
    }

    #[test]
    fn a_tool_of_the_provider_runs_there_or_here() {
        assert_eq!(of_provider("bash_20250124"), Some(OfProvider::Here));
        assert_eq!(of_provider("web_search_20260209"), Some(OfProvider::There));
        assert_eq!(of_provider("paint_20270101"), Some(OfProvider::NotKnown));
        assert_eq!(of_provider("function"), None);
        assert_eq!(of_provider("a_b"), None);
    }

    #[test]
    fn a_pattern_names_a_field_or_none() {
        for one in [
            r#""{""#,
            r#""""#,
            r#"r"\{.*\}""#,
            "/\\{[\\s\\S]*\\}/",
            "/^```json/",
            r#""```json""#,
            r#""json""#,
            "0",
            "-1",
            "re.S",
            "raw.indexOf(\"{\")",
        ] {
            assert!(!names_a_field(one), "{one}");
        }
        for one in [
            r#"/"query": "(.*)"/"#,
            r#"r'"id": "(.*)"'"#,
            r#""\"id\": ""#,
            r#""ident""#,
            "'ident'",
        ] {
            assert!(names_a_field(one), "{one}");
        }
    }
}
