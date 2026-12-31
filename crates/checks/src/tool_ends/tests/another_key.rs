//! Code of a tool under a key that does not say so: `{ name, inputSchema, request: (args) => .. }`.

use super::compare_ecma::compared;

/// Differences for certain and tools that are open.
fn told(tool: &str, call: &str) -> (usize, usize) {
    let source = format!(
        r#"
import {{ Server }} from "@modelcontextprotocol/sdk/server/index.js";
import {{ CallToolRequestSchema, ListToolsRequestSchema }} from "@modelcontextprotocol/sdk/types.js";
const TOOLS = [{{ name: "tides", description: "d", inputSchema: {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }}, {tool} }}];
const server = new Server({{ name: "a", version: "1" }}, {{ capabilities: {{ tools: {{}} }} }});
server.setRequestHandler(ListToolsRequestSchema, async () => ({{ tools: TOOLS.map(({{ name, description, inputSchema }}) => ({{ name, description, inputSchema }})) }}));
server.setRequestHandler(CallToolRequestSchema, async (request) => {{
  const tool = TOOLS.find((one) => one.name === request.params.name);
  if (!tool) {{ throw new Error("Unknown tool"); }}
  return {call};
}});
"#
    );
    let found = compared(&[("a.ts", &source)]);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn a_call_with_the_arguments_shows_that_it_is_the_code() {
    let call = "fetch(tool.request(request.params.arguments ?? {}))";
    assert_eq!(told("request: (a) => look(a.port)", call), (0, 0));
    assert_eq!(told("request: (a) => look(a.harbour)", call), (1, 0));
    assert_eq!(told("request(a) { return look(a.harbour); }", call), (1, 0));
}

/// Nothing calls it, so it may be there for something else.
#[test]
fn a_function_that_nothing_calls_is_no_fault() {
    let shown = "render: ({ args }) => look(args.harbour)";
    assert_eq!(told(shown, "1"), (0, 1));
    assert_eq!(told("render: ({ result }) => look(result)", "1"), (0, 1));
}
