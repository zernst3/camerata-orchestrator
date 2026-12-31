//! A function of the app that makes a tool from two schemas: one that a model is told, and one
//! that the code checks the arguments with.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

const MAKER: &str = r#"
import { z } from "zod";
export function defineTool(options) {
  const { name, description, shown, inputSchema, handler } = options;
  const jsonSchema = z.toJSONSchema(shown, { target: "draft-2020-12" });
  const run = async (raw, context) => { const input = inputSchema.parse(raw); return handler(input, context); };
  return [{ name, description, inputSchema: jsonSchema }, run];
}
"#;

const SERVER: &str = r#"
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { CallToolRequestSchema, ListToolsRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import { tidesTool, handleTides } from "./tides";
const server = new Server({ name: "harbour", version: "1" });
const ALL = [{ definition: tidesTool, handler: handleTides }];
server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: ALL.map((one) => one.definition) }));
server.setRequestHandler(CallToolRequestSchema, async (request) => {
  const { name, arguments: args } = request.params;
  const tool = ALL.find((one) => one.definition.name === name);
  if (!tool) throw new Error("Unknown tool");
  return tool.handler(args, { user: "u" });
});
"#;

fn told(shown: &str, checked: &str) -> Compared {
    let tool = format!(
        r#"
import {{ z }} from "zod";
import {{ defineTool }} from "./define";
export const [tidesTool, handleTides] = defineTool({{
  name: "tides",
  description: "t",
  shown: z.object({{ {shown} }}),
  inputSchema: z.object({{ {checked} }}),
  handler: async (input, context) => tides.of(input.port.trim(), input.days.toFixed()),
}});
"#
    );
    compared(&[
        ("src/define.ts", MAKER),
        ("src/tides.ts", &tool),
        ("src/server.ts", SERVER),
    ])
}

#[test]
fn a_default_of_the_check_stands_in() {
    for (shown, checked) in [
        (
            "port: z.string(), days: z.number()",
            "port: z.string(), days: z.number()",
        ),
        (
            "port: z.string(), days: z.number().optional()",
            "port: z.string(), days: z.number().default(3)",
        ),
    ] {
        let found = told(shown, checked);
        assert_eq!(
            (found.agree, lines(&found), found.not_compared.len()),
            (1, vec![], 0),
            "{shown}"
        );
    }
}

#[test]
fn what_the_model_is_told_counts() {
    let both = "port: z.string(), days: z.number().optional()";
    for (shown, checked) in [(both, both), (both, "port: z.string(), days: z.number()")] {
        let found = lines(&told(shown, checked));
        assert!(
            found.len() == 1 && found[0].contains("tides may lack days"),
            "{checked}: {found:?}"
        );
    }
    // Another name on the side of the model is not passed over.
    for shown in [
        "port: z.string(), day: z.number()",
        "harbour: z.string(), days: z.number()",
    ] {
        let found = told(shown, "port: z.string(), days: z.number()");
        assert_eq!(found.agree, 0, "{shown}");
        assert!(
            found.differences.len() + found.not_compared.len() > 0,
            "{shown}"
        );
    }
}
