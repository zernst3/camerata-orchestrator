//! Tools in a style of the code's own in TypeScript, and tools of packages beside `ai`. Every
//! fault has a correct twin that looks like it, and what is not shown must say so.

use super::compare_ecma::{compared, lines};
use super::described_in;
use crate::tool_ends::compare::Compared;

fn is_quiet(source: &str) -> Compared {
    let found = compared(&[("src/a.ts", source)]);
    assert_eq!(found.lines(), [""; 0], "{source}");
    assert!(found.agree > 0, "{source}");
    found
}

fn is_fault(source: &str, part: &str) {
    let found = compared(&[("src/a.ts", source)]);
    let said = lines(&found);
    assert_eq!(said.len(), 1, "{source}\n{:#?}", found.lines());
    assert!(said[0].contains(part), "{part}: {said:?}");
}

fn is_open(source: &str, part: &str) {
    let found = compared(&[("src/a.ts", source)]);
    assert_eq!(lines(&found), [""; 0], "{source}");
    let said = found.lines();
    let is_said = said
        .iter()
        .any(|l| l.contains("Can't tell") && l.contains(part));
    assert!(is_said, "{part}: {said:#?}");
}

/// The same tool with its fields written for each package. `FIELDS` becomes `term` and `size`.
const SCHEMAS: [(&str, &str); 4] = [
    (
        "import { z } from \"zod\";",
        "z.object({ term: z.string(), size: z.number().optional() })",
    ),
    (
        "import { Schema } from \"effect\";",
        "Schema.Struct({ term: Schema.String, size: Schema.optional(Schema.Number) })",
    ),
    (
        "import { Type } from \"@sinclair/typebox\";",
        "Type.Object({ term: Type.String(), size: Type.Optional(Type.Number()) })",
    ),
    (
        "import * as v from \"valibot\";",
        "v.object({ term: v.string(), size: v.optional(v.number()) })",
    ),
];

#[test]
fn an_object_with_a_schema_and_its_code_is_a_tool() {
    for (import, schema) in SCHEMAS {
        let tool = |code: &str| {
            format!(
                "{import}\nregistry.add({{ name: \"search\", description: \"s\", input: {schema}, execute: {code} }});"
            )
        };
        for code in [
            "(input, context) => find(input.term.trim(), input.size ?? 5)",
            "async ({ term, size = 5 }) => find(term.trim(), size)",
            "(input) => run(function* () { return yield* find(input.term.trim(), input.size ?? 5); })",
        ] {
            is_quiet(&tool(code));
        }
        for code in [
            "(input, context) => find(input.query.trim(), input.size ?? 5)",
            "async ({ query, size = 5 }) => find(query.trim(), size)",
        ] {
            is_fault(&tool(code), "query");
        }
        // Which fields there are is known. Where they go is not.
        is_open(&tool("(input) => engine.find(input)"), "engine.find");
    }
}

#[test]
fn a_schema_under_a_name_and_a_schema_made_of_another_are_read() {
    let source = r#"
import { Schema } from "effect";
const Base = Schema.Struct({ term: Schema.String });
class Input extends Schema.Class<Input>("Input")({ ...Base.fields, size: Schema.optional(Schema.Number) }) {}
tools.add({ name: "search", description: "s", input: Input, execute: (input) => find(input.term.trim(), input.size) });
"#;
    assert_eq!(described_in(source).len(), 1);
    assert!(described_in(source)[0].starts_with("search(size?, term)"));
    is_quiet(source);
    is_fault(&source.replace("input.term", "input.text"), "text");
}

#[test]
fn a_class_for_each_tool_is_a_tool() {
    let own = r#"
import { z } from "zod";
export class Search extends Tool {
  name = "search";
  description = "s";
  schema = z.object({ term: z.string(), size: z.number().optional() });
  async execute(args) { return find(args.term.trim(), args.size ?? 5); }
}
"#;
    let to_base = r#"
import { z } from "zod";
export class Search extends Tool {
  constructor(private index) {
    super({ name: "search", description: "s", schema: z.object({ term: z.string(), size: z.number() }) });
  }
  async run({ term, size }) { return this.index.find(term.trim(), size); }
}
"#;
    is_quiet(own);
    is_quiet(to_base);
    is_fault(&own.replace("args.term", "args.query"), "query");
    let renamed = to_base.replace("{ term, size }", "{ query, size }");
    is_fault(&renamed.replace("term.trim()", "query.trim()"), "query");
    // No field of it is described, so it may be something else that `run` gets.
    let other = to_base.replace("{ term, size }", "{ app }");
    is_open(
        &other.replace("term.trim(), size", "app.x.y"),
        "no call shows",
    );
    is_open(
        &own.replace(
            "find(args.term.trim(), args.size ?? 5)",
            "engine.find(args)",
        ),
        "engine.find",
    );
    // A class with a name that holds no fields is none.
    let other =
        "export class Job { name = \"search\"; async run(args) { return go(args.query); } }";
    assert_eq!(described_in(other), [""; 0]);
}

#[test]
fn a_tool_that_takes_nothing_needs_no_parameter() {
    let tool = |code: &str| {
        format!("import {{ Schema }} from \"effect\";\ntools.add({{ name: \"list\", description: \"s\", input: Schema.Struct({{}}), execute: {code} }});")
    };
    is_quiet(&tool("(_, context) => all(context.user)"));
    is_quiet(&tool("() => all()"));
}

const LANGCHAIN: &str = r#"
import { tool } from "@langchain/core/tools";
import { createAgent } from "langchain";
import { z } from "zod";
const search = tool(async (input) => find(input.term.trim()), {
  name: "search", description: "s", schema: z.object({ term: z.string() }),
});
export const agent = createAgent({ model: "m", tools: [search] });
"#;

const MASTRA: &str = r#"
import { createTool } from "@mastra/core/tools";
import { z } from "zod";
export const search = createTool({
  id: "search", description: "s", inputSchema: z.object({ term: z.string() }),
  execute: async (input) => find(input.term.trim()),
});
"#;

#[test]
fn tools_of_langchain_and_mastra_are_read() {
    let older = MASTRA
        .replace("async (input)", "async ({ context })")
        .replace("input.term", "context.term");
    for source in [LANGCHAIN, MASTRA, &older] {
        is_quiet(source);
        is_fault(&source.replace(".term.trim()", ".query.trim()"), "query");
    }
    // A field of its own that is called `context` is no wrapper.
    let own = MASTRA
        .replace("term: z.string()", "context: z.string()")
        .replace("input.term", "input.context");
    is_quiet(&own);
    is_open(
        &LANGCHAIN.replace("find(input.term.trim())", "engine.find(input)"),
        "engine.find",
    );
}

/// An MCP server whose tool writes what the model gives to a table.
const TABLE: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { pgTable, text, uuid } from "drizzle-orm/pg-core";
import { z } from "zod";
export const orders = pgTable("orders", { id: uuid(), title: text(), note: text() });
export async function create(db, params) {
  const { teamId, ...rest } = params;
  return db.insert(orders).values({ ...rest, teamId });
}
const server = new McpServer({ name: "shop", version: "1" });
server.registerTool("create_order", { description: "s", inputSchema: { title: z.string(), note: z.string().optional() } }, async (params) => {
  await create(db, { ...params, teamId: team() });
  return { content: [{ type: "text", text: "done" }] };
});
"#;

#[test]
fn fields_that_are_columns_have_their_place() {
    is_quiet(TABLE);
    is_quiet(&TABLE.replace(
        "db.insert(orders).values({ ...rest, teamId })",
        "db.update(orders).set(rest)",
    ));
    // The table has no such column, so where the field ends up is not known.
    is_open(
        &TABLE.replace("note: text()", "remark: text()"),
        "create_order",
    );
    is_open(
        &TABLE.replace(
            "db.insert(orders).values({ ...rest, teamId })",
            "store.save(rest)",
        ),
        "create_order",
    );
}

#[test]
fn fields_that_the_written_type_has_have_their_place() {
    let typed = |kind: &str| {
        TABLE
            .replace(
                "db.insert(orders).values({ ...rest, teamId })",
                "store.save(rest)",
            )
            .replace("create(db, params) {", "create(db, params: Params) {")
            + kind
    };
    for kind in [
        "type Params = { teamId: string; title: string; note?: string };",
        "interface Params { teamId: string; title: string; note?: string }",
        "type Params = { teamId: string } & Partial<Order>;\ninterface Order { title: string; note: string }",
        "type Params = Omit<Order, \"id\">;\ntype Order = { id: string; title: string; note: string };",
        "type Params = Pick<Order, \"title\" | \"note\">;",
    ] {
        is_quiet(&typed(kind));
    }
    for kind in [
        "type Params = { teamId: string; title: string; remark?: string };",
        "type Params = Omit<Order, \"note\">;\ntype Order = { title: string; note: string };",
        "interface Params extends Base { teamId: string }",
        "",
    ] {
        is_open(&typed(kind), "create_order");
    }
}

#[test]
fn what_only_says_what_happened_hides_no_field() {
    let tool = |code: &str| LANGCHAIN.replace("async (input) => find(input.term.trim())", code);
    for code in [
        "async (input) => { await rights.ask({ action: \"search\", metadata: input }); return find(input.term.trim()); }",
        "async (input) => { onToolStart(input); return find(input.term.trim()); }",
        "async (input) => { const seen = {}; seen.args = input; return find(input.term.trim()); }",
    ] {
        is_quiet(&tool(code));
        is_fault(&tool(&code.replace("input.term", "input.query")), "query");
    }
    // Kept by something of the app, it may be read anywhere.
    let kept = "async (input) => { queue.last = input; return find(1); }";
    is_open(&tool(kept), "search");
}
