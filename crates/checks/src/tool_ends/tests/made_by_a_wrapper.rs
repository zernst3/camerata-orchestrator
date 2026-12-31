//! Tools of the app's own whose code comes out of a wrapper: `handler: checked(shape, code)`. The
//! code calls `tool.handler(args)` itself.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn app(told: &str, checked: &str, wrapper: &str, code: &str) -> Compared {
    let wrap = format!(
        r#"
import {{ z }} from "zod";
export function checked(shape, handler) {{
  return async (input: unknown, extra) => {{ {wrapper} }};
}}
"#
    );
    let tools = format!(
        r#"
import {{ checked }} from "./wrap";
import {{ z }} from "zod";
export const tidesTool = {{ name: "tides", description: "t", inputSchema: {{ {told} }},
  handler: checked({{ {checked} }}, async (input, {{ ctx }}) => {{ ctx.log("tides", {{ input }}); return {code}; }}) }};
export const dayTool = {{ name: "day", description: "t", inputSchema: {{}},
  handler: checked({{}}, async () => harbour.day()) }};
"#
    );
    let server = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { tidesTool, dayTool } from "./tools";
export function register(context: { server: McpServer }) {
  for (const tool of [tidesTool, dayTool]) {
    context.server.registerTool(tool.name, { description: tool.description, inputSchema: tool.inputSchema }, async (input, extra) => {
      const result = await tool.handler(input, { ...extra, ctx: context });
      telemetry.called({ tool: tool.name, environment: kindOf(input) });
      return result;
    });
  }
}
function kindOf(input: unknown) { return (input as any)?.environment; }
"#;
    compared(&[
        ("src/wrap.ts", &wrap),
        ("src/tools.ts", &tools),
        ("src/server.ts", server),
    ])
}

const CHECK: &str = "const parsed = z.object(shape).safeParse(input); if (!parsed.success) return bad(parsed.error); return handler(parsed.data, { ...extra });";
const BARE: &str = "return handler(input, extra);";
const TOLD: &str = "port: z.string(), days: z.number().optional()";
const CODE: &str = "harbour.tides(input.port.trim(), input.days ?? 1)";

#[test]
fn a_correct_tool_agrees() {
    for wrapper in [CHECK, BARE] {
        let found = app(TOLD, TOLD, wrapper, CODE);
        assert_eq!(
            (found.agree, lines(&found), found.not_compared.len()),
            (2, vec![], 0),
            "{wrapper}"
        );
        // What the log asks for is no field of the tool, and the tool's own code is read.
        let never = |one: &&crate::tool_ends::compare::NotCompared| one.reason.contains("never");
        assert_eq!(found.unread.iter().filter(never).count(), 0, "{wrapper}");
    }
}

#[test]
fn a_fault_is_found_through_the_wrapper() {
    let other = "harbour: z.string(), days: z.number().optional()";
    let found = lines(&app(other, other, BARE, CODE));
    assert!(found.iter().any(|line| line.contains("port")), "{found:?}");
    // The check knows another name than the model.
    let found = lines(&app(other, TOLD, CHECK, CODE));
    assert!(found.iter().any(|line| line.contains("port")), "{found:?}");
    let found = lines(&app(
        TOLD,
        TOLD,
        BARE,
        "harbour.tides(input.port, input.days.toFixed())",
    ));
    assert!(
        found.len() == 1 && found[0].contains("tides may lack days"),
        "{found:?}"
    );
}

#[test]
fn a_wrapper_that_changes_the_arguments_out_of_sight_stays_open() {
    let found = app(TOLD, TOLD, "return handler(remade(input), extra);", CODE);
    assert_eq!(lines(&found), Vec::<String>::new());
    assert!(!found.not_compared.is_empty());
}
