//! What an app puts around each of its own tools on the way to the model: more fields, a check of
//! the arguments, a value of its own.

use super::compare_ecma::{compared, lines};

/// Tools that agree, faults, and what nobody can tell.
fn told(files: &[(&str, &str)]) -> (usize, usize, usize) {
    let found = compared(files);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

const TOOLS: &str = r#"
import { z } from "zod";
export const TOOLS = [
  { name: "find_ship", description: "b", args: { harbour: z.string() }, run: ({ fleet, harbour }, api) => api.get(fleet.trim() + harbour.trim()) },
  { name: "list_ships", description: "b", args: {}, run: async ({ fleet }, api) => { return api.get(fleet.trim()); } },
];
"#;

/// A server that shows each tool with `schema`, and runs it with `body`.
fn server(schema: &str, body: &str) -> String {
    format!(
        r#"
import {{ McpServer }} from "@modelcontextprotocol/sdk/server/mcp.js";
import {{ z }} from "zod";
import {{ TOOLS }} from "./tools";
function schemaOf(def) {{ return z.object({{ fleet: z.string(), ...def.args }}); }}
async function runTool(def, args) {{
  {body}
}}
export function make(server: McpServer) {{
  for (const def of TOOLS) {{
    server.registerTool(def.name, {{ description: def.description, inputSchema: {schema} }}, async (args) => {{ return await runTool(def, args); }});
  }}
}}
"#
    )
}

fn served(schema: &str, body: &str) -> (usize, usize, usize) {
    told(&[("tools.ts", TOOLS), ("server.ts", &server(schema, body))])
}

const RUN: &str = "return def.run(args, api);";

#[test]
fn a_field_that_every_tool_gets_on_the_way_is_part_of_its_description() {
    for schema in [
        "schemaOf(def)",
        "z.object({ fleet: z.string(), ...def.args })",
        "z.object(def.args).extend({ fleet: z.string() })",
        "z.object(def.args).safeExtend({ fleet: z.string() })",
        "z.object(def.args).merge(z.object({ fleet: z.string() }))",
    ] {
        assert_eq!(served(schema, RUN), (2, 0, 0), "{schema}");
    }
    // The field under another name is a fault in both tools.
    for schema in [
        "z.object({ flotilla: z.string(), ...def.args })",
        "z.object(def.args).extend({ flotilla: z.string() })",
        "def.args",
    ] {
        assert_eq!(served(schema, RUN), (0, 2, 0), "{schema}");
    }
    // What stands beside the fields is not shown.
    for schema in [
        "z.object({ ...shared(), ...def.args })",
        "z.object(def.args).extend(shared())",
    ] {
        assert_eq!(served(schema, RUN).1, 0, "{schema}");
    }
}

#[test]
fn a_field_that_the_runner_sets_need_not_be_described() {
    for body in [
        "return def.run({ ...args, fleet: await current() }, api);",
        "const input = { ...args }; input.fleet = await current(); return def.run(input, api);",
    ] {
        assert_eq!(served("def.args", body), (2, 0, 0), "{body}");
    }
    let other = "return def.run({ ...args, flotilla: await current() }, api);";
    assert_eq!(served("def.args", other), (0, 2, 0));
}

#[test]
fn a_check_with_the_schema_of_the_tool_itself_says_nothing_new() {
    for body in [
        "return def.run(z.object(def.args).parse(args), api);",
        "const checked = z.object(def.args).safeParse(args); if (!checked.success) throw new Error(\"no\"); return def.run(checked.data, api);",
    ] {
        let tools = TOOLS.replace("{ fleet, harbour }", "{ harbour }");
        let tools = tools.replace("fleet.trim() + ", "").replace("async ({ fleet })", "async ({})");
        let tools = tools.replace("fleet.trim()", "1");
        let ends = |tools: &str| told(&[("tools.ts", tools), ("server.ts", &server("def.args", body))]);
        assert_eq!(ends(&tools), (2, 0, 0), "{body}");
        let fault = tools.replace("harbour })", "haven })").replace("({ harbour }", "({ haven }");
        let fault = fault.replace("harbour.trim()", "haven.trim()");
        assert_eq!(ends(&fault), (1, 1, 0), "{body}");
    }
}

#[test]
fn an_empty_list_of_arguments_takes_nothing_and_an_empty_schema_says_nothing() {
    let with = |key: &str, read: &str| {
        let tools = format!(
            r#"
import {{ client }} from "./client";
export const tools = [{{ name: "list_ships", description: "b", {key}: {{}}, run: async (args) => {{ return find({read}); }} }}];
export async function answer(block) {{ const tool = tools.find((t) => t.name === block.name); return tool.run(block.input); }}
export const go = (messages) => client.messages.create({{ messages, tools }});
"#
        );
        told(&[("a.ts", &tools)])
    };
    assert_eq!(with("args", "1"), (1, 0, 0));
    assert_eq!(with("args", "args.harbour.trim()"), (0, 1, 0));
    assert_eq!(with("inputSchema", "args.harbour.trim()"), (0, 0, 1));
    // Beside zod, it is a list of fields as well.
    let zod = "inputSchema: {}, outputSchema: z.object({ port: z.string() }), unused";
    let zod = |read: &str| {
        let source = format!(
            r#"
import {{ z }} from "zod";
import {{ client }} from "./client";
export const tools = [{{ name: "list_ships", description: "b", {zod}: 1, run: async (args) => {{ return find({read}); }} }}];
export async function answer(block) {{ const tool = tools.find((t) => t.name === block.name); return tool.run(block.input); }}
export const go = (messages) => client.messages.create({{ messages, tools }});
"#
        );
        told(&[("a.ts", &source)])
    };
    assert_eq!(zod("1"), (1, 0, 0));
    assert_eq!(zod("args.harbour.trim()"), (0, 1, 0));
}

#[test]
fn a_change_before_the_check_leaves_the_fields_as_they_are() {
    let with = |schema: &str, field: &str| {
        let server = format!(
            r#"
import {{ McpServer }} from "@modelcontextprotocol/sdk/server/mcp.js";
import {{ z }} from "zod";
import {{ counted }} from "./counted";
const server = new McpServer({{ name: "port", version: "1" }});
server.registerTool("find_ship", {{ description: "b", inputSchema: {schema} }}, async (args) => ({{ content: [{{ type: "text", text: args.{field}.trim() }}] }}));
"#
        );
        let counted = r#"
export function counted(name, schema, report) {
  const standard = schema["~standard"];
  return { "~standard": { ...standard, validate: async (args) => { const r = await standard.validate(args); if (r.issues) report(name); return r; } } };
}
"#;
        told(&[("a.ts", &server), ("counted.ts", counted)])
    };
    for schema in [
        "z.preprocess(tidy, z.object({ harbour: z.string() }))",
        "counted(\"find_ship\", z.object({ harbour: z.string() }), log)",
    ] {
        assert_eq!(with(schema, "harbour"), (1, 0, 0), "{schema}");
        assert_eq!(with(schema, "haven"), (0, 1, 0), "{schema}");
    }
    let hidden = "other(\"find_ship\", z.object({ harbour: z.string() }))";
    assert_eq!(with(hidden, "haven"), (0, 0, 1));
}

#[test]
fn a_second_function_of_a_tool_reads_fields_too() {
    let with = |confirm: &str| {
        let source = format!(
            r#"
import {{ McpServer }} from "@modelcontextprotocol/sdk/server/mcp.js";
import {{ z }} from "zod";
const ask = () => true;
export const TOOLS = [
  {{ name: "sink_ship", description: "b", args: {{ harbour: z.string(), note: z.string().optional() }}, {confirm} run: (args) => sink(args.harbour.trim(), args.note) }},
];
async function runTool(def, args) {{
  if (def.confirm && !(await def.confirm(args))) return "no";
  return def.run(args);
}}
export function make(server: McpServer) {{
  for (const def of TOOLS) {{
    server.registerTool(def.name, {{ description: def.description, inputSchema: def.args }}, async (args) => {{ return await runTool(def, args); }});
  }}
}}
"#
        );
        compared(&[("a.ts", &source)])
    };
    for confirm in [
        "",
        "confirm: () => ask(),",
        "confirm: (args) => ask(args.harbour.trim()),",
    ] {
        let found = with(confirm);
        assert_eq!((found.agree, lines(&found)), (1, vec![]), "{confirm}");
    }
    let fault = with("confirm: (args) => ask(args.haven.trim()),");
    assert_eq!(lines(&fault).len(), 1, "{fault:#?}");
    assert!(lines(&fault)[0].contains("needs haven"));
    let hidden = with("confirm: confirmWith(client),");
    assert_eq!(
        (hidden.differences.len(), hidden.not_compared.len()),
        (0, 1)
    );
}
