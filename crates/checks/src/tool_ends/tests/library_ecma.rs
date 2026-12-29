//! Tools that a library makes from a description and code side by side, and gives to a model as
//! an object. Every fault has a correct twin beside it, and what is not shown stays open.

use super::compare_ecma::{compared, lines};
use super::{described, ends};
use crate::tool_ends::compare::Compared;

/// One tool of the package `ai`, given to a model as `load`.
fn tool(schema: &str, code: &str) -> String {
    format!(
        r#"
import {{ generateText, tool }} from "ai";
import {{ z }} from "zod";
import {{ orders }} from "./orders";
const load = tool({{ description: "Loads an order", inputSchema: {schema}, execute: {code} }});
export const answer = (prompt) => generateText({{ prompt, tools: {{ load }} }});
"#
    )
}

fn one(source: &str) -> Compared {
    compared(&[("src/a.ts", source)])
}

fn is_quiet(source: &str, agree: usize) {
    let found = one(source);
    assert_eq!(found.lines(), [""; 0], "{source}");
    assert_eq!(found.agree, agree, "{source}");
}

fn is_open(source: &str, part: &str) {
    let found = one(source);
    assert_eq!(lines(&found), [""; 0], "{source}");
    let said = found.lines();
    let mut open = said
        .iter()
        .filter(|l| l.starts_with("Can't tell") || l.starts_with("Not read"));
    assert!(open.any(|l| l.contains(part)), "{part}: {said:#?}");
}

fn is_fault(source: &str, part: &str) {
    let found = one(source);
    let said = lines(&found);
    assert_eq!(said.len(), 1, "{source}\n{:#?}", found.lines());
    assert!(said[0].contains(part), "{part}: {said:#?}");
}

const ID: &str = "z.object({ orderId: z.string() })";

#[test]
fn the_two_ends_beside_one_another_are_compared() {
    for (right, wrong) in [
        (
            "async ({ orderId }) => orders.load(orderId.trim())",
            "async ({ id }) => orders.load(id.trim())",
        ),
        (
            "async (input) => orders.load(input.orderId.trim())",
            "async (input) => orders.load(input.id.trim())",
        ),
        (
            "async function (input, { toolCallId }) { return orders.load(input.orderId.trim(), toolCallId); }",
            "async function (input, { toolCallId }) { return orders.load(input.id.trim(), toolCallId); }",
        ),
        (
            "async ({ orderId: id }) => orders.load(id.trim())",
            "async ({ id: orderId }) => orders.load(orderId.trim())",
        ),
    ] {
        is_quiet(&tool(ID, right), 1);
        is_fault(&tool(ID, wrong), "id");
    }
}

#[test]
fn a_schema_is_read_in_every_form_the_library_takes() {
    let code = "async (input) => orders.load(input.orderId.trim(), input.note)";
    for schema in [
        "z.object({ orderId: z.string(), note: z.string().optional() })",
        "zodSchema(z.object({ orderId: z.string(), note: z.string().optional() }))",
        "jsonSchema({ type: \"object\", properties: { orderId: {}, note: {} }, required: [\"orderId\"] })",
        "z.union([z.object({ orderId: z.string() }), z.object({ orderId: z.string(), note: z.string() })])",
        "z.discriminatedUnion(\"kind\", [z.object({ kind: z.literal(\"a\").optional(), orderId: z.string(), note: z.string() }), z.object({ kind: z.literal(\"b\").optional(), orderId: z.string() })])",
        "z.object({ ...base.shape, note: z.string().optional() })",
        "z.object({ ...rest, note: z.string().optional() })",
        "z.object({ orderId: base.shape.orderId, note: z.string().optional() })",
        "short ? z.object({ orderId: z.string() }) : z.object({ orderId: z.string(), note: z.string() })",
        "schemaFor(short)",
    ] {
        let source = tool(schema, code)
            .replace("tool }", "jsonSchema, tool, zodSchema }")
            + r#"
const base = z.object({ orderId: z.string() });
const { page, ...rest } = z.object({ page: z.number(), orderId: z.string() }).shape;
function schemaFor(short) {
  if (short) return z.object({ orderId: z.string() });
  return z.object({ orderId: z.string(), note: z.string() });
}
"#;
        is_quiet(&source, 1);
        is_fault(&source.replace("input.orderId", "input.order"), "order");
    }
    is_open(&tool("schemas[kind]", code), "may have more fields");
    is_open(&tool("makeSchema()", code), "may have more fields");
}

#[test]
fn a_tool_is_called_what_it_stands_under() {
    let made = "tool({ description: \"d\", inputSchema: z.object({}), execute: async () => 1 })";
    let head = "import { streamText, tool } from \"ai\";\nimport { z } from \"zod\";\n";
    for (source, name) in [
        (format!("streamText({{ tools: {{ now: {made} }} }});"), "now"),
        (format!("const clock = {made};\nstreamText({{ tools: {{ now: clock }} }});"), "now"),
        (format!("const now = {made};\nconst tools = {{ now }};\nstreamText({{ tools }});"), "now"),
        (format!("const make = () => {made};\nstreamText({{ tools: {{ now: make() }} }});"), "now"),
        (format!("function make(user) {{ return {made}; }}\nconst tools = {{ ...{{ now: make(1) }} }};\nstreamText({{ tools }});"), "now"),
        (format!("const now = {made};\nstreamText({{ tools: {{ ...(old ? {{ now }} : {{}}) }} }});"), "now"),
        (format!("const tools = {{}};\ntools.now = {made};\nstreamText({{ tools }});"), "now"),
        (format!("export const clock = {made};"), "clock"),
    ] {
        let found = ends(&[("src/a.ts", &format!("{head}{source}"))]);
        assert_eq!(described(&found), [format!("{name}() by itself()")], "{source}");
    }
    // The object stands in another file.
    let found = ends(&[
        ("src/clock.ts", &format!("{head}export const clock = {made};")),
        ("src/run.ts", "import { streamText } from \"ai\";\nimport { clock } from \"./clock\";\nstreamText({ tools: { now: clock } });"),
    ]);
    assert_eq!(described(&found), ["now() by itself()"]);
}

/// Two tools, and a call that asks for one by its name.
fn asked(more: &str) -> String {
    format!(
        r#"
import {{ hasToolCall, streamText, tool }} from "ai";
import {{ z }} from "zod";
const search = tool({{ description: "s", inputSchema: z.object({{}}), execute: async () => 1 }});
const refundOrder = tool({{ description: "r", inputSchema: z.object({{}}), execute: async () => 1 }});
export const answer = (prompt, isOwner, more) => streamText({{ prompt, tools: {{ search, refundOrder }}, {more} }});
"#
    )
}

#[test]
fn a_name_asked_for_beside_the_tools_must_be_one_of_them() {
    for more in [
        "activeTools: [\"search\", \"NAME\"]",
        "activeTools: isOwner ? [\"search\", \"NAME\"] : [\"search\"]",
        "activeTools: [\"search\", ...(isOwner ? [\"NAME\"] : [])]",
        "toolChoice: { type: \"tool\", toolName: \"NAME\" }",
        "stopWhen: hasToolCall(\"NAME\")",
        "stopWhen: [hasToolCall(\"NAME\")]",
        "onStepFinish: ({ toolCalls }) => toolCalls.some((call) => call.toolName === \"NAME\")",
    ] {
        is_quiet(&asked(&more.replace("NAME", "refundOrder")), 2);
        let wrong = asked(&more.replace("NAME", "refundOrders"));
        is_fault(&wrong, "no tool refundOrders [refundOrder]");
        // The code may add a tool of that name.
        let hidden = wrong.replace("refundOrder }", "refundOrder, ...more }");
        is_open(&hidden, "`refundOrders`");
    }
    // Text that only looks like a name.
    is_quiet(
        &asked("toolChoice: \"required\", system: \"refundOrders\""),
        2,
    );
}

#[test]
fn a_tool_without_code_is_answered_by_its_name() {
    let client = |page: &str| {
        let tools = r#"
import { streamText, tool } from "ai";
import { z } from "zod";
const confirm = tool({ description: "Asks the user", inputSchema: z.object({ text: z.string() }) });
export const answer = (prompt) => streamText({ prompt, tools: { confirm } });
"#;
        compared(&[("src/a.ts", tools), ("src/page.tsx", page)])
    };
    for (page, is_name) in [
        (
            "export const Part = ({ part }) => part.type === \"tool-confirm\" ? <Ask part={part} /> : null;",
            true,
        ),
        (
            "export function Part({ part }) { switch (part.type) { case \"tool-confirm\": return <Ask />; default: return null; } }",
            true,
        ),
        // Many a text is compared with a text, and only the first kind can be nothing else.
        (
            "useChat({ onToolCall({ toolCall }) { if (toolCall.toolName === \"confirm\") ask(toolCall.input); } });",
            false,
        ),
    ] {
        let found = client(page);
        assert_eq!((found.lines().len(), found.agree), (0, 1), "{page}: {:#?}", found.lines());
        let other = client(&page.replace("confirm", "approve"));
        let said = lines(&other);
        assert_eq!((said.len(), other.not_compared.len()), (usize::from(is_name), usize::from(!is_name)), "{page}");
        assert!(said.iter().all(|l| l.contains("confirm is answered as approve")), "{said:?}");
    }
    // A page may still show what older tools said, and this one is answered beside them.
    let both = client("export const Part = ({ part }) => part.type === \"tool-confirm\" || part.type === \"tool-approve\" ? <Ask /> : null;");
    assert_eq!((both.lines().len(), both.agree), (0, 1));
    // Code that takes every call may take this one, unless what it waits for is this tool.
    let takes_all = "export const Part = ({ part }) => part.type === \"tool-NAME\" ? <Ask /> : isToolUIPart(part) ? <Any /> : null;";
    let old = client(&takes_all.replace("NAME", "getWeather"));
    assert_eq!((lines(&old).len(), old.not_compared.len()), (0, 1));
    let renamed = client(&takes_all.replace("NAME", "confirmOrder"));
    assert_eq!(lines(&renamed).len(), 1, "{:#?}", renamed.lines());
    let all = client(
        "export const Part = ({ part }) => isToolUIPart(part) ? <Any part={part} /> : null;",
    );
    assert!(
        all.lines()[0].contains("without asking for its name"),
        "{:#?}",
        all.lines()
    );
}

/// A tool of a server that speaks the protocol for tools.
fn served(schema: &str, code: &str) -> String {
    format!(
        r#"
import {{ McpServer }} from "@modelcontextprotocol/sdk/server/mcp.js";
import {{ z }} from "zod";
const server = new McpServer({{ name: "shop" }});
server.registerTool("load", {{ description: "Loads an order", inputSchema: {schema} }}, {code});
const withErrors = (code, text) => async (...args) => {{ try {{ return await code(...args); }} catch {{ return text; }} }};
const run = (name, code) => async (args) => {{ check(name); return code(args); }};
"#
    )
}

#[test]
fn a_tool_of_a_server_is_read_through_its_wrappers() {
    let shape = "{ orderId: z.string() }";
    for code in [
        "async ({ orderId }) => orders.load(orderId.trim())",
        "async (args) => orders.load(args.orderId.trim())",
        "withErrors(async (args) => orders.load(args.orderId.trim()), \"failed\")",
        "run(\"load\", async (args) => orders.load(args.orderId.trim()))",
        "async (args) => { const { page, ...more } = args; return orders.load(more.orderId.trim()); }",
    ] {
        for schema in [shape, "z.object({ orderId: z.string() })", "z.object({ orderId: z.string() }).shape"] {
            let source = served(schema, code);
            let found = one(&source);
            assert_eq!(lines(&found), [""; 0], "{source}");
            assert_eq!((found.agree, found.not_compared.len()), (1, 0), "{source}: {:#?}", found.lines());
        }
        let wrong = served(shape, &code.replace("orderId", "order"));
        is_fault(&wrong, "order");
    }
}

/// A function that two tools share reads what each of them gives it.
#[test]
fn a_shared_function_reads_the_field_each_tool_gives() {
    let source = |second: &str| {
        format!(
            r#"
import {{ generateText, tool }} from "ai";
import {{ z }} from "zod";
const plain = (text) => text.trim().toLowerCase();
const label = tool({{ description: "l", inputSchema: z.object({{ name: z.string() }}), execute: async ({{ name }}) => mail.label(plain(name)) }});
const move = tool({{ description: "m", inputSchema: z.object({{ folder: z.string() }}), execute: async ({{ {second} }}) => mail.move(plain({second})) }});
generateText({{ tools: {{ label, move }} }});
"#
        )
    };
    is_quiet(&source("folder"), 2);
    is_fault(&source("folderName"), "folderName");
}

#[test]
fn a_part_that_cannot_be_read_leaves_only_its_own_tool_open() {
    let code = "async ({ orderId }) => orders.load(orderId.trim())";
    let page = "\nexport const Page = () => <p>Orders & refunds</p>;";
    let source = tool(ID, code) + page;
    let found = compared(&[("src/a.tsx", &source)]);
    assert_eq!(
        (found.lines().len(), found.agree),
        (0, 1),
        "{:#?}",
        found.lines()
    );
    let broken = tool(
        ID,
        "async ({ orderId }) => { const x = = @; return orders.load(orderId.trim()); }",
    );
    is_open(&broken, "could not be read");
}

#[test]
fn a_tool_that_is_not_shown_is_named() {
    let given = |tools: &str| {
        format!("import {{ streamText }} from \"ai\";\nimport {{ search }} from \"@acme/tools\";\nexport const a = (more, name) => streamText({{ tools: {tools} }});")
    };
    // It comes with both its ends from a package.
    is_quiet(&given("{ search }"), 0);
    is_open(
        &given("{ now: make() }"),
        "a tool that the code does not show",
    );
    is_open(
        &given("load(name)"),
        "a list of tools that the code does not show",
    );
}
