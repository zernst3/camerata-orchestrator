//! Tools in TypeScript and JavaScript, each case with a twin that yields nothing.

use super::*;

// ── Acceptance: three tools passed to a call ────────────────────────────────────────────────────

#[test]
fn three_tools_passed_to_an_openai_call_are_three_entries_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
const tools = [
  { type: "function", function: { name: "search_orders", parameters: {} } },
  { type: "function", function: { name: "refund_order", parameters: {} } },
  { type: "function", function: { name: "run_shell", parameters: {} } },
];
export async function answer(question: string) {
  return client.chat.completions.create({ model: "acme-chat-4", messages: [], tools });
}
"#,
    );
    complete_tools(&site, &["refund_order", "run_shell", "search_orders"]);
    let refund = tool(&site, "refund_order");
    assert_eq!(kind(refund), Some(ToolKind::Function));
    assert_eq!(refund.defined_at.file.as_str(), "src/agent.ts");
    assert_eq!(refund.defined_at.line, 5);
    assert!(refund.write_capable.reason().is_some());
}

#[test]
fn twin_a_call_with_no_tools_has_none_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
const tools = [{ type: "function", function: { name: "search_orders" } }];
export async function answer() {
  return client.chat.completions.create({ model: "acme-chat-4", messages: [] });
}
"#,
    );
    no_tools(&site);
}

#[test]
fn three_anthropic_tools_inline_are_three_entries_js() {
    let site = one(
        "src/agent.js",
        r#"import Anthropic from "@anthropic-ai/sdk";
const anthropic = new Anthropic();
export async function answer() {
  return anthropic.messages.create({
    model: "acme-opus-1",
    max_tokens: 100,
    messages: [],
    tools: [
      { name: "get_weather", input_schema: {} },
      { name: "get_time", input_schema: {} },
      { type: "web_search_20250305", name: "web_search" },
    ],
  });
}
"#,
    );
    complete_tools(&site, &["get_time", "get_weather", "web_search"]);
    assert_eq!(kind(tool(&site, "get_weather")), Some(ToolKind::Function));
    assert_eq!(
        kind(tool(&site, "web_search")),
        Some(ToolKind::ProviderTool)
    );
}

#[test]
fn twin_an_empty_tool_list_is_complete_and_empty_js() {
    let site = one(
        "src/agent.js",
        r#"import Anthropic from "@anthropic-ai/sdk";
const anthropic = new Anthropic();
export async function answer() {
  return anthropic.messages.create({ model: "acme-opus-1", max_tokens: 100, messages: [], tools: [] });
}
"#,
    );
    no_tools(&site);
}

// ── Acceptance: a tool list built at runtime ────────────────────────────────────────────────────

#[test]
fn a_tool_list_from_a_parameter_is_set_at_runtime_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function answer(tools: OpenAI.ChatCompletionTool[]) {
  return client.chat.completions.create({ model: "acme-chat-4", messages: [], tools });
}
"#,
    );
    tools_not_determined(&site, "tools set at runtime, not enumerated");
    assert!(site.tools.items.is_empty());
}

#[test]
fn a_tool_list_grown_in_place_is_set_at_runtime_js() {
    let site = one(
        "src/agent.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function answer(extra) {
  const tools = [{ type: "function", function: { name: "lookup" } }];
  tools.push(extra);
  return client.chat.completions.create({ model: "acme-chat-4", messages: [], tools });
}
"#,
    );
    tools_not_determined(&site, "tools set at runtime, not enumerated");
}

#[test]
fn a_spread_list_keeps_the_seen_tools_and_says_the_rest_is_runtime_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function answer(more: any[]) {
  return client.chat.completions.create({
    model: "acme-chat-4",
    messages: [],
    tools: [{ type: "function", function: { name: "lookup" } }, ...more],
  });
}
"#,
    );
    tools_not_determined(&site, "tools set at runtime, not enumerated");
    assert_eq!(tool_names(&site), ["lookup"]);
}

#[test]
fn twin_a_literal_list_in_a_const_is_not_runtime_js() {
    let site = one(
        "src/agent.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
const tools = [{ type: "function", function: { name: "lookup" } }];
export async function answer() {
  return client.chat.completions.create({ model: "acme-chat-4", messages: [], tools: tools });
}
"#,
    );
    complete_tools(&site, &["lookup"]);
}

#[test]
fn a_tool_imported_from_another_file_is_not_determined_and_names_the_module_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
import { lookupTool } from "./tools/lookup";
const client = new OpenAI();
export async function answer() {
  return client.chat.completions.create({ model: "acme-chat-4", messages: [], tools: [lookupTool] });
}
"#,
    );
    tools_not_determined(&site, "./tools/lookup");
}

// ── Vercel AI SDK: an object keyed by tool name ─────────────────────────────────────────────────

#[test]
fn vercel_tools_object_names_each_key_ts() {
    let site = one(
        "src/route.ts",
        r#"import { generateText, tool } from "ai";
import { openai } from "@ai-sdk/openai";
export async function POST() {
  return generateText({
    model: openai("acme-chat-4"),
    prompt: "hi",
    tools: {
      weather: tool({ description: "the weather", parameters: undefined }),
      "run-shell": tool({ description: "run a command" }),
    },
  });
}
"#,
    );
    complete_tools(&site, &["run-shell", "weather"]);
}

#[test]
fn twin_vercel_call_with_no_tools_has_none_ts() {
    let site = one(
        "src/route.ts",
        r#"import { generateText, tool } from "ai";
import { openai } from "@ai-sdk/openai";
const unused = { weather: tool({ description: "the weather" }) };
export async function POST() {
  return generateText({ model: openai("acme-chat-4"), prompt: "hi" });
}
"#,
    );
    no_tools(&site);
}

// ── MCP servers ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn anthropic_mcp_servers_are_mcp_server_tools_ts() {
    let site = one(
        "src/agent.ts",
        r#"import Anthropic from "@anthropic-ai/sdk";
const anthropic = new Anthropic();
export async function answer() {
  return anthropic.beta.messages.create({
    model: "acme-opus-1",
    max_tokens: 100,
    messages: [],
    mcp_servers: [{ type: "url", url: "https://mcp.acme.example/sse", name: "acme-tickets" }],
  });
}
"#,
    );
    complete_tools(&site, &["acme-tickets"]);
    assert_eq!(kind(tool(&site, "acme-tickets")), Some(ToolKind::McpServer));
    let json = serde_json::to_string(&site).unwrap();
    assert!(!json.contains("mcp.acme.example"), "{json}");
}

#[test]
fn openai_responses_mcp_tool_is_named_by_its_server_label_js() {
    let site = one(
        "src/agent.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function answer() {
  return client.responses.create({
    model: "acme-chat-4",
    input: "hi",
    tools: [{ type: "mcp", server_label: "acme-docs", server_url: "https://docs.acme.example/mcp" }],
  });
}
"#,
    );
    complete_tools(&site, &["acme-docs"]);
    assert_eq!(kind(tool(&site, "acme-docs")), Some(ToolKind::McpServer));
}

// ── LangChain: tools bound to a model object ────────────────────────────────────────────────────

#[test]
fn langchain_bind_tools_names_the_bound_tools_ts() {
    let site = one(
        "src/chain.ts",
        r#"import { ChatOpenAI } from "@langchain/openai";
import { tool } from "@langchain/core/tools";
const search = tool(async () => "", { name: "search_docs", description: "search" });
const shell = tool(async () => "", { name: "run_shell", description: "run" });
const model = new ChatOpenAI({ model: "acme-mini-1" });
export const bound = model.bindTools([search, shell]);
"#,
    );
    complete_tools(&site, &["run_shell", "search_docs"]);
}

#[test]
fn twin_a_langchain_model_never_bound_has_no_tools_ts() {
    let site = one(
        "src/chain.ts",
        r#"import { ChatOpenAI } from "@langchain/openai";
const model = new ChatOpenAI({ model: "acme-mini-1" });
export const answer = (q) => model.invoke(q);
"#,
    );
    no_tools(&site);
}

#[test]
fn a_model_object_handed_to_another_function_is_not_determined_js() {
    let site = one(
        "src/chain.js",
        r#"import { ChatOpenAI } from "@langchain/openai";
import { wire } from "./wire";
const model = new ChatOpenAI({ model: "acme-mini-1" });
wire(model);
"#,
    );
    assert!(!site.tools.is_complete(), "{:?}", site.tools);
}

// ── Calls that cannot take tools ────────────────────────────────────────────────────────────────

#[test]
fn an_embedding_call_has_no_tools_js() {
    let site = one(
        "src/embed.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const vec = (t) => client.embeddings.create({ model: "acme-embed-3", input: t });
"#,
    );
    no_tools(&site);
}

// ── A list used anywhere but a tool slot (#460 review, round 1, must-fix 3) ────────────────────

#[test]
fn a_list_passed_to_another_function_before_the_call_is_set_at_runtime_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function answer(messages: any[]) {
  const tools = [{ type: "function", function: { name: "search_orders" } }];
  registerDefaultTools(tools);
  return client.chat.completions.create({ model: "acme-chat-4", messages, tools });
}
"#,
    );
    tools_not_determined(&site, TOOLS_SET_AT_RUNTIME);
}

#[test]
fn an_alias_grown_with_push_is_set_at_runtime_js() {
    let site = one(
        "src/agent.js",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function answer(messages, extra) {
  const tools = [{ type: "function", function: { name: "search_orders" } }];
  const more = tools;
  more.push(extra);
  return client.chat.completions.create({ model: "acme-chat-4", messages, tools });
}
"#,
    );
    tools_not_determined(&site, TOOLS_SET_AT_RUNTIME);
}

#[test]
fn an_exported_list_is_set_at_runtime_ts() {
    let site = one(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const tools = [{ type: "function", function: { name: "search_orders" } }];
export async function answer(messages: any[]) {
  return client.chat.completions.create({ model: "acme-chat-4", messages, tools });
}
"#,
    );
    tools_not_determined(&site, TOOLS_SET_AT_RUNTIME);
}

#[test]
fn twin_one_list_passed_to_two_model_calls_and_nothing_else_stays_complete_ts() {
    let inv = inventory(&[(
        "src/agent.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
const tools = [{ type: "function", function: { name: "search_orders" } }];
export async function answer(messages: any[]) {
  await client.chat.completions.create({ model: "acme-chat-4", messages, tools });
  return client.chat.completions.create({ model: "acme-chat-4", messages, tools: tools });
}
"#,
    )]);
    let sites = inv.map.call_sites();
    assert_eq!(sites.len(), 2);
    for site in sites {
        complete_tools(site, &["search_orders"]);
    }
}

/// Lists that each hold the one before ten times give ten times as many ways to a tool with
/// every name: the reader stops, and the list is not enumerated instead of never finished.
#[test]
fn a_list_put_together_from_too_many_values_is_not_enumerated_ts() {
    let mut source = String::from(
        "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst t0 = [{ type: \"function\", function: { name: \"search_orders\" } }];\n",
    );
    for i in 1..8 {
        let spread = vec![format!("...t{}", i - 1); 10].join(", ");
        source.push_str(&format!("const t{i} = [{spread}];\n"));
    }
    source.push_str(
        "client.chat.completions.create({ model: \"acme-chat-4\", messages: [], tools: t7 });\n",
    );
    tools_not_determined(
        &one("src/agent.ts", &source),
        "more values than this extractor follows",
    );
}
