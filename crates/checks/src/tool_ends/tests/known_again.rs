//! Code that makes a text of a whole tool call to know the same call again, and keeps it in a map:
//! nothing reads a field out of that.

use super::compare_ecma::compared;

/// How many tools are open, and how many have a field that nobody reads: `note` has no reader in
/// the code that runs the tool, so all depends on where the whole call goes.
fn told(before: &str) -> (usize, usize) {
    let source = format!(
        r#"
import {{ Server }} from "@modelcontextprotocol/sdk/server/index.js";
import {{ CallToolRequestSchema, ListToolsRequestSchema }} from "@modelcontextprotocol/sdk/types.js";
const TOOLS = [{{ name: "tides", description: "d", inputSchema: {{ type: "object", properties: {{ port: {{ type: "string" }}, note: {{ type: "string" }} }}, required: ["port", "note"] }}, run: async (args) => look(args.port) }}];
const calls = new Map<string, {{ print: string; result: Promise<unknown> }}>();
const server = new Server({{ name: "a", version: "1" }}, {{ capabilities: {{ tools: {{}} }} }});
server.setRequestHandler(ListToolsRequestSchema, async () => ({{ tools: TOOLS.map(({{ name, description, inputSchema }}) => ({{ name, description, inputSchema }})) }}));
server.setRequestHandler(CallToolRequestSchema, async (request, extra) => {{
  {before}
  const tool = TOOLS.find((one) => one.name === request.params.name);
  if (!tool) {{ throw new Error("Unknown tool"); }}
  return tool.run(request.params.arguments ?? {{}});
}});
"#
    );
    let found = compared(&[("a.ts", &source)]);
    assert_eq!(found.differences.len(), 0);
    (found.not_compared.len(), found.unread.len())
}

#[test]
fn a_text_of_the_call_is_kept() {
    let kept = "const print = JSON.stringify(request.params); const prior = calls.get(\"1\"); if (prior) { if (prior.print !== print) { throw new Error(\"x\"); } return prior.result; } calls.set(\"1\", { print, result: work });";
    assert_eq!(told(""), (0, 1));
    assert_eq!(told(kept), (0, 1));
    assert_eq!(told("const print = String(request.params);"), (0, 1));
}

/// It goes to code that is not shown, or is made a call again.
#[test]
fn a_text_of_the_call_that_goes_on() {
    let sent = "const print = JSON.stringify(request.params); const answer = await remote.run(print); if (answer) { return answer; }";
    assert_eq!(told(sent), (1, 0));
    let again = "const print = JSON.stringify(request.params); const all = calls.set(\"1\", { print }); again(JSON.parse(all.get(\"1\").print));";
    assert_eq!(told(again), (1, 0));
}
