//! `if (!args) throw ..` asks whether there are arguments at all. They come without a single field
//! as well, so a field that is missing is still missing after it.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn script(before: &str, code: &str, needed: &str) -> Compared {
    let source = format!(
        r#"
import {{ Server }} from "@modelcontextprotocol/sdk/server/index.js";
import {{ CallToolRequestSchema, ListToolsRequestSchema }} from "@modelcontextprotocol/sdk/types.js";
const server = new Server({{ name: "harbour", version: "1" }});
server.setRequestHandler(ListToolsRequestSchema, async () => ({{ tools: [
  {{ name: "tides", description: "t", inputSchema: {{ type: "object", properties: {{ port: {{ type: "string" }}, day: {{ type: "string" }} }}, required: [{needed}] }} }},
] }}));
server.setRequestHandler(CallToolRequestSchema, async (request) => {{
  const args = request.params.arguments;
  {before}
  switch (request.params.name) {{
    case "tides": {code} return tides.of(args.port.trim(), args.day);
    default: throw new Error("Unknown tool");
  }}
}});
"#
    );
    compared(&[("src/index.ts", &source)])
}

const BEFORE: &[&str] = &[
    "",
    "if (!args) throw new Error(\"none\");",
    "if (!request.params.arguments) { throw new Error(\"none\"); }",
    "if (args === undefined) throw new Error(\"none\");",
];

#[test]
fn a_field_may_still_be_missing() {
    for before in BEFORE {
        let found = lines(&script(before, "", "\"day\""));
        assert!(
            found.len() == 1 && found[0].contains("tides may lack port"),
            "{before}: {found:?}"
        );
        let refused = script(
            before,
            "if (!args.port) throw new Error(\"no port\");",
            "\"day\"",
        );
        assert_eq!((refused.agree, refused.held.len()), (0, 1), "{before}");
        let correct = script(before, "", "\"port\", \"day\"");
        assert_eq!((correct.agree, lines(&correct)), (1, vec![]), "{before}");
    }
}

#[test]
fn a_check_of_all_fields_may_ask_for_this_one() {
    let found = script(
        "if (!isValid(args)) throw new Error(\"bad\");",
        "",
        "\"day\"",
    );
    assert_eq!((found.agree, lines(&found)), (1, vec![]));
}
