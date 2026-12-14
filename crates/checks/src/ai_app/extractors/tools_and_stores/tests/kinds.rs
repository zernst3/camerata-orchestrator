//! What kind of tool each entry is (#460 review, round 1, must-fix 4). A vendor-defined tool
//! that the product's own code runs (a shell, a text editor, a computer) is never labeled a
//! tool the provider runs, and a type the reviewed tables do not list is not determined.

use super::*;

#[test]
fn an_anthropic_bash_tool_is_run_by_the_product_ts() {
    let site = one(
        "src/agent.ts",
        r#"import Anthropic from "@anthropic-ai/sdk";
const client = new Anthropic();
export const run = () =>
  client.messages.create({
    model: "acme-opus-1",
    max_tokens: 100,
    messages: [],
    tools: [{ type: "bash_20250124", name: "bash" }],
  });
"#,
    );
    complete_tools(&site, &["bash"]);
    assert_eq!(kind(tool(&site, "bash")), Some(ToolKind::Function));
}

#[test]
fn an_openai_local_shell_tool_is_run_by_the_product_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

def run(prompt):
    return client.responses.create(model="acme-chat-4", input=prompt, tools=[{"type": "local_shell"}])
"#,
    );
    complete_tools(&site, &["local_shell"]);
    assert_eq!(kind(tool(&site, "local_shell")), Some(ToolKind::Function));
}

#[test]
fn a_gemini_computer_use_tool_is_run_by_the_product_py() {
    let site = one(
        "app/agent.py",
        r#"from google import genai
from google.genai import types

client = genai.Client()

def run():
    return client.models.generate_content(
        model="acme-pro-1",
        contents="hi",
        config=types.GenerateContentConfig(tools=[types.Tool(computer_use=types.ComputerUse())]),
    )
"#,
    );
    complete_tools(&site, &["computer_use"]);
    assert_eq!(kind(tool(&site, "computer_use")), Some(ToolKind::Function));
}

#[test]
fn a_tool_type_not_in_the_reviewed_lists_is_not_determined_js() {
    let site = one(
        "src/agent.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const run = (input) =>
  client.responses.create({ model: "acme-chat-4", input, tools: [{ type: "acme_tool_1" }] });
"#,
    );
    complete_tools(&site, &["acme_tool_1"]);
    not_determined(
        &tool(&site, "acme_tool_1").kind,
        "the tool type `acme_tool_1` is not in the reviewed list",
    );
}

#[test]
fn a_named_tool_of_an_unlisted_type_is_not_determined_py() {
    let site = one(
        "app/agent.py",
        r#"import anthropic

client = anthropic.Anthropic()

def run():
    return client.messages.create(
        model="acme-opus-1",
        max_tokens=10,
        messages=[],
        tools=[{"type": "acme_tool_20990101", "name": "acme"}],
    )
"#,
    );
    complete_tools(&site, &["acme"]);
    not_determined(&tool(&site, "acme").kind, "is not in the reviewed list");
}

#[test]
fn a_vercel_provider_tool_held_in_a_name_is_a_provider_tool_ts() {
    let site = one(
        "src/agent.ts",
        r#"import { generateText } from "ai";
import { openai } from "@ai-sdk/openai";
const webSearch = openai.tools.webSearchPreview();
export const run = (prompt: string) =>
  generateText({ model: openai("acme-chat-4"), prompt, tools: { web_search: webSearch } });
"#,
    );
    complete_tools(&site, &["web_search"]);
    assert_eq!(
        kind(tool(&site, "web_search")),
        Some(ToolKind::ProviderTool)
    );
}

#[test]
fn a_vercel_tool_imported_from_another_file_has_no_kind_ts() {
    let site = one(
        "src/agent.ts",
        r#"import { generateText } from "ai";
import { openai } from "@ai-sdk/openai";
import { lookup } from "./tools";
export const run = (prompt: string) =>
  generateText({ model: openai("acme-chat-4"), prompt, tools: { lookup } });
"#,
    );
    complete_tools(&site, &["lookup"]);
    not_determined(&tool(&site, "lookup").kind, "imported");
}

#[test]
fn twin_an_anthropic_web_search_tool_stays_a_provider_tool_py() {
    let site = one(
        "app/agent.py",
        r#"import anthropic

client = anthropic.Anthropic()

def run():
    return client.messages.create(
        model="acme-opus-1",
        max_tokens=10,
        messages=[],
        tools=[{"type": "web_search_20250305", "name": "web_search", "max_uses": 3}],
    )
"#,
    );
    complete_tools(&site, &["web_search"]);
    assert_eq!(
        kind(tool(&site, "web_search")),
        Some(ToolKind::ProviderTool)
    );
}

#[test]
fn twin_a_vercel_tool_defined_in_the_file_is_a_function_ts() {
    let site = one(
        "src/agent.ts",
        r#"import { generateText, tool } from "ai";
import { openai } from "@ai-sdk/openai";
const lookup = tool({ description: "find an order", parameters: {}, execute: async () => "ok" });
export const run = (prompt: string) =>
  generateText({ model: openai("acme-chat-4"), prompt, tools: { lookup } });
"#,
    );
    complete_tools(&site, &["lookup"]);
    assert_eq!(kind(tool(&site, "lookup")), Some(ToolKind::Function));
}

#[test]
fn an_openai_shell_tool_follows_its_environment_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

def run(prompt):
    return client.responses.create(
        model="acme-chat-4",
        input=prompt,
        tools=[{"type": "shell", "environment": {"type": "local"}}],
    )
"#,
    );
    assert_eq!(kind(tool(&site, "shell")), Some(ToolKind::Function));
}

#[test]
fn an_openai_shell_tool_with_no_environment_is_not_determined_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const run = (input: string) =>
  client.responses.create({ model: "acme-chat-4", input, tools: [{ type: "shell" }] });
"#,
    );
    not_determined(&tool(&site, "shell").kind, "`environment`");
}

#[test]
fn twin_an_openai_shell_tool_in_a_hosted_container_is_a_provider_tool_js() {
    let site = one(
        "src/agent.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const run = (input) =>
  client.responses.create({
    model: "acme-chat-4",
    input,
    tools: [{ type: "shell", environment: { type: "container_auto" } }],
  });
"#,
    );
    assert_eq!(kind(tool(&site, "shell")), Some(ToolKind::ProviderTool));
}

// ── An MCP server the client configures (#460 review, round 4) ──────────────────────────────

#[test]
fn an_anthropic_mcp_toolset_is_an_mcp_server_ts() {
    let site = one(
        "src/agent.ts",
        r#"import Anthropic from "@anthropic-ai/sdk";
const client = new Anthropic();
export const run = () =>
  client.beta.messages.create({
    model: "acme-opus-1",
    max_tokens: 100,
    messages: [],
    mcp_servers: [{ type: "url", url: "https://mcp.acme.example/sse", name: "acme-docs" }],
    tools: [{ type: "mcp_toolset", mcp_server_name: "acme-docs" }],
  });
"#,
    );
    assert_eq!(kind(tool(&site, "mcp_toolset")), Some(ToolKind::McpServer));
}

#[test]
fn an_anthropic_mcp_toolset_is_an_mcp_server_py() {
    let site = one(
        "app/agent.py",
        r#"import anthropic

client = anthropic.Anthropic()

def run():
    return client.beta.messages.create(
        model="acme-opus-1",
        max_tokens=100,
        messages=[],
        tools=[{"type": "mcp_toolset", "mcp_server_name": "acme-docs"}],
    )
"#,
    );
    assert_eq!(kind(tool(&site, "mcp_toolset")), Some(ToolKind::McpServer));
}

#[test]
fn an_anthropic_versioned_mcp_toolset_is_an_mcp_server_js() {
    let site = one(
        "src/agent.js",
        r#"import Anthropic from "@anthropic-ai/sdk";
const client = new Anthropic();
export const run = () =>
  client.beta.messages.create({
    model: "acme-opus-1",
    max_tokens: 100,
    messages: [],
    tools: [{ type: "mcp_toolset_20251120", mcp_server_name: "acme-docs" }],
  });
"#,
    );
    assert_eq!(
        kind(tool(&site, "mcp_toolset_20251120")),
        Some(ToolKind::McpServer)
    );
}

#[test]
fn twin_an_anthropic_web_search_stays_a_provider_tool_ts() {
    let site = one(
        "src/agent.ts",
        r#"import Anthropic from "@anthropic-ai/sdk";
const client = new Anthropic();
export const run = () =>
  client.messages.create({
    model: "acme-opus-1",
    max_tokens: 100,
    messages: [],
    tools: [{ type: "web_search_20250305", name: "web_search" }],
  });
"#,
    );
    assert_eq!(
        kind(tool(&site, "web_search")),
        Some(ToolKind::ProviderTool)
    );
}
