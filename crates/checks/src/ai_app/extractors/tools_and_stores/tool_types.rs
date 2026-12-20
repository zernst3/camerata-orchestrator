//! Who runs a vendor-defined tool: the vendor's servers, or the product's own code (#460 review,
//! round 1, must-fix 4).
//!
//! A tool a request lists by `type` (Anthropic, OpenAI), by a Gemini `Tool` field, or through a
//! Vercel AI SDK provider factory (`openai.tools.webSearchPreview()`) is defined by the vendor.
//! Some of those the vendor runs (web search, code execution), and the map labels them
//! [`ToolKind::ProviderTool`]. Others only have a vendor schema: the product's own code carries
//! out what the model asks (a shell, a text editor, a computer, a memory store), so the map
//! labels them [`ToolKind::Function`], the kind for a tool the product runs. A security
//! reviewer reads exactly this difference: a shell the product runs on its own host is not
//! something the provider runs.
//! Anthropic's `mcp_toolset` names an MCP server the client configures, so it is a
//! [`ToolKind::McpServer`], not a tool the provider runs (#460 review, round 4).
//!
//! These strings are external ground truth that changes after any model's training data
//! (ORCH-TRAINING-CUTOFF-1), so each row cites where it was read and when. Any type not in
//! these rows gets `kind` not determined with the reason "the tool type `X` is not in the
//! reviewed list"; the type is still the tool's name.
//!
//! Sources, checked 2026-12-12:
//! - Anthropic: the tool reference page, <https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-reference>
//!   (its "Execution" column: server or client), and the tool use overview,
//!   <https://platform.claude.com/docs/en/agents-and-tools/tool-use/overview>: "Client tools
//!   (including user-defined tools and tools with Anthropic-defined schemas, such as `bash` and
//!   `text_editor`) run in your application"; "Server tools (such as `web_search`, `web_fetch`,
//!   `code_execution`, and `tool_search`) run on Anthropic's infrastructure".
//! - OpenAI: the tool type definitions of the `openai` Python SDK 3.68.0, generated from
//!   OpenAI's OpenAPI spec (`openai/types/responses/*_tool_param.py`, `tool_param.py`). The
//!   docs host (developers.openai.com) could not be reached from the build session, so each
//!   row quotes the SDK's docstring for the type.
//! - Google Gemini: the `Tool` fields of the `google-genai` Python SDK 3.9.0
//!   (`google/genai/types.py`, `class Tool`), with their descriptions. The docs host
//!   (aistudio.google.com) could not be reached from the build session.
//!
//! A versioned type (`bash_20250124`, `web_search_preview_2025_03_11`) matches its row's base
//! name followed by `_` and digits. A camelCase name (a Gemini JavaScript field such as
//! `googleSearch`, a Vercel factory such as `webSearchPreview` or `textEditor_20250124`) is read
//! in snake_case first.

use crate::ai_app::inventory::ToolKind;

/// Who runs a tool of a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Runs {
    /// The vendor's servers: [`ToolKind::ProviderTool`].
    Vendor,
    /// The product's own code, from a vendor schema: [`ToolKind::Function`].
    Product,
    /// An MCP server the client configures, which the vendor's connector calls:
    /// [`ToolKind::McpServer`]. Neither the vendor nor the product runs its tools.
    Mcp,
}

/// One reviewed tool type.
#[derive(Debug, Clone, Copy)]
pub(super) struct ToolType {
    /// The type (or Gemini field) without a version suffix.
    pub base: &'static str,
    pub runs: Runs,
    /// The vendor whose reference lists it. A citation for reviewers, read by the tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub vendor: &'static str,
    /// What the source says, in its words. A citation for reviewers, read by the tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub source: &'static str,
}

const fn row(
    base: &'static str,
    runs: Runs,
    vendor: &'static str,
    source: &'static str,
) -> ToolType {
    ToolType {
        base,
        runs,
        vendor,
        source,
    }
}

use Runs::{Mcp, Product, Vendor};

/// Every reviewed tool type. Checked 2026-12-12 against the sources in the module docs.
pub(super) const TOOL_TYPES: &[ToolType] = &[
    // Anthropic, tool reference "Execution" column.
    row("web_search", Vendor, "anthropic", "Server"),
    row("web_fetch", Vendor, "anthropic", "Server"),
    row("code_execution", Vendor, "anthropic", "Server"),
    row("advisor", Vendor, "anthropic", "Server"),
    row("tool_search_tool_regex", Vendor, "anthropic", "Server"),
    row("tool_search_tool_bm25", Vendor, "anthropic", "Server"),
    row("mcp_toolset", Mcp, "anthropic", "Server (MCP connector)"),
    row("memory", Product, "anthropic", "Client"),
    row("bash", Product, "anthropic", "Client"),
    row("text_editor", Product, "anthropic", "Client"),
    row("computer", Product, "anthropic", "Client"),
    row(
        "computer_toolset",
        Product,
        "anthropic",
        "Client (client toolset)",
    ),
    row(
        "browser_toolset",
        Product,
        "anthropic",
        "Client (client toolset)",
    ),
    row("wait", Product, "anthropic", "Client"),
    // OpenAI, `openai` Python SDK 3.68.0 tool docstrings. `web_search` and `computer` share a
    // base with Anthropic's rows and agree with them.
    row(
        "web_search",
        Vendor,
        "openai",
        "Search the Internet for sources related to the prompt.",
    ),
    row(
        "computer",
        Product,
        "openai",
        "A tool that controls a virtual computer.",
    ),
    row(
        "web_search_preview",
        Vendor,
        "openai",
        "This tool searches the web for relevant results to use in a response.",
    ),
    row(
        "file_search",
        Vendor,
        "openai",
        "A tool that searches for relevant content from uploaded files.",
    ),
    row(
        "code_interpreter",
        Vendor,
        "openai",
        "A tool that runs Python code to help generate a response to a prompt.",
    ),
    row(
        "image_generation",
        Vendor,
        "openai",
        "A tool that generates images using the GPT image models.",
    ),
    row(
        "local_shell",
        Product,
        "openai",
        "A tool that allows the model to execute shell commands in a local environment.",
    ),
    row(
        "computer_use_preview",
        Product,
        "openai",
        "A tool that controls a virtual computer.",
    ),
    row(
        "apply_patch",
        Product,
        "openai",
        "Allows the assistant to create, delete, or update files using unified diffs.",
    ),
    // Google Gemini, `google-genai` 3.9.0 `Tool` field descriptions.
    row(
        "google_search",
        Vendor,
        "google",
        "Tool to support Google Search in Model. Powered by Google.",
    ),
    row(
        "google_search_retrieval",
        Vendor,
        "google",
        "Specialized retrieval tool that is powered by Google Search.",
    ),
    row(
        "url_context",
        Vendor,
        "google",
        "Tool to support URL context retrieval.",
    ),
    row(
        "google_maps",
        Vendor,
        "google",
        "Tool that allows grounding the model's response with geospatial context.",
    ),
    row(
        "file_search",
        Vendor,
        "google",
        "Tool to retrieve knowledge from Semantic Retrieval corpora.",
    ),
    row(
        "enterprise_web_search",
        Vendor,
        "google",
        "Tool to support searching public web data, powered by Vertex AI Search.",
    ),
    row(
        "retrieval",
        Vendor,
        "google",
        "System will always execute the provided retrieval tool(s).",
    ),
    row(
        "computer_use",
        Product,
        "google",
        "Tool to support the model interacting directly with the computer. If enabled, it \
         automatically populates computer-use specific Function Declarations.",
    ),
];

/// The Gemini `Tool` fields that each name one vendor-defined tool (both spellings), read by
/// the tools reader as a tool entry named by the field.
pub(super) const GEMINI_TOOL_FIELDS: &[&str] = &[
    "googleSearch",
    "google_search",
    "googleSearchRetrieval",
    "google_search_retrieval",
    "codeExecution",
    "code_execution",
    "urlContext",
    "url_context",
    "googleMaps",
    "google_maps",
    "fileSearch",
    "file_search",
    "computerUse",
    "computer_use",
    "enterpriseWebSearch",
    "enterprise_web_search",
    "retrieval",
];

/// The OpenAI `shell` tool: OpenAI's container or the product's machine, as its
/// `environment.type` says (`openai` SDK 3.68.0: `container_auto` "Automatically creates a
/// container for this request", `container_reference` "References a container created with the
/// /v1/containers endpoint", `local` "Use a local computer environment").
pub(super) const SHELL: &str = "shell";

/// What a `shell` tool's `environment.type` says about who runs it.
pub(super) fn shell_environment(environment_type: &str) -> Option<ToolKind> {
    match environment_type {
        "container_auto" | "container_reference" => Some(ToolKind::ProviderTool),
        "local" => Some(ToolKind::Function),
        _ => None,
    }
}

/// The kind of a vendor-defined tool of `type_name`, or the reason it is not determined.
pub(super) fn kind_of(type_name: &str) -> Result<ToolKind, String> {
    let snake = snake_case(type_name);
    let found = TOOL_TYPES.iter().find(|t| matches_base(&snake, t.base));
    match found {
        Some(t) => Ok(match t.runs {
            Runs::Vendor => ToolKind::ProviderTool,
            Runs::Product => ToolKind::Function,
            Runs::Mcp => ToolKind::McpServer,
        }),
        None => Err(match super::names::refusal(type_name, "the tool type") {
            Some(refused) => format!("{refused}, so its kind is not determined"),
            None => format!("the tool type `{type_name}` is not in the reviewed list"),
        }),
    }
}

/// `web_search_20250305` and `web_search_preview_2025_03_11` match their base; `web_search`
/// matches `web_search` and never `web_search_preview`.
fn matches_base(type_name: &str, base: &str) -> bool {
    if type_name == base {
        return true;
    }
    type_name
        .strip_prefix(base)
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|rest| {
            !rest.is_empty()
                && rest.starts_with(|c: char| c.is_ascii_digit())
                && rest.chars().all(|c| c.is_ascii_digit() || c == '_')
        })
}

/// `googleSearch` to `google_search`, `textEditor_20250124` to `text_editor_20250124`.
fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_and_camel_case_types_match_their_rows() {
        assert_eq!(kind_of("bash_20250124"), Ok(ToolKind::Function));
        assert_eq!(kind_of("textEditor_20250124"), Ok(ToolKind::Function));
        assert_eq!(kind_of("web_search_20250305"), Ok(ToolKind::ProviderTool));
        assert_eq!(
            kind_of("web_search_preview_2025_03_11"),
            Ok(ToolKind::ProviderTool)
        );
        assert_eq!(kind_of("googleSearch"), Ok(ToolKind::ProviderTool));
        assert_eq!(kind_of("computerUse"), Ok(ToolKind::Function));
        assert_eq!(kind_of("computer_use_preview"), Ok(ToolKind::Function));
        assert_eq!(kind_of("mcp_toolset"), Ok(ToolKind::McpServer));
    }

    #[test]
    fn a_base_never_matches_a_longer_name() {
        assert!(!matches_base("web_search_preview", "web_search"));
        assert!(!matches_base("bashful", "bash"));
        assert!(!matches_base("bash_", "bash"));
        assert!(kind_of("acme_tool_1").is_err());
    }

    #[test]
    fn every_row_has_a_source() {
        for t in TOOL_TYPES {
            assert!(!t.source.is_empty() && !t.vendor.is_empty(), "{t:?}");
        }
    }
}
