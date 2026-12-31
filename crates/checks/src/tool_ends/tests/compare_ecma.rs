//! Planted faults and their correct twins in JavaScript and TypeScript, from the code to the
//! result.

use super::ends;
use crate::tool_ends::compare::{compare, Compared, Kind};

pub(super) const TOOLS: &str = r#"
export const tools = [
  {
    name: "get_order",
    description: "Look up one order",
    input_schema: { type: "object", properties: { orderId: { type: "string" }, note: { type: "string" } }, required: ["orderId"] },
  },
  {
    name: "refund_order",
    description: "Give the money back",
    input_schema: { type: "object", properties: { orderId: { type: "string" }, amount: { type: "number" } }, required: ["orderId", "amount"] },
  },
];
"#;

/// The loop around the SDK, which runs tools with `run`.
pub(super) fn looped(run: &str) -> String {
    format!(
        r#"
import {{ tools }} from "./tools";
import {{ client }} from "./client";
export async function answer(messages, session) {{
  const response = await client.messages.create({{ model: "m", max_tokens: 900, messages, tools }});
  const results = [];
  for (const block of response.content) {{
    if (block.type === "tool_use") {{
      const result = await run(block.name, block.input, session);
      results.push({{ type: "tool_result", tool_use_id: block.id, content: JSON.stringify(result) }});
    }}
  }}
  return results;
}}
async function run(name, args, session) {{
{run}
}}
"#
    )
}

const BOTH: &str = r#"
  switch (name) {
    case "get_order": return orders.load(args.orderId);
    case "refund_order": return payments.refund(args.orderId, args.amount);
    default: return { error: `unknown tool ${name}` };
  }
"#;

pub(super) fn compared(files: &[(&str, &str)]) -> Compared {
    compare(&ends(files))
}

/// The result for the tools above and one way to run them.
pub(super) fn with(run: &str) -> Compared {
    compared(&[("src/tools.ts", TOOLS), ("src/loop.ts", &looped(run))])
}

/// Each difference in one line, with both places. A person decides about the ones of spelling.
pub(super) fn lines(found: &Compared) -> Vec<String> {
    let certain = found.differences.iter().map(|d| (d, ""));
    let held = found.held.iter().map(|d| match d.kind {
        Kind::RefusedWithout { .. } => (d, ""),
        _ => (d, " spelling"),
    });
    certain
        .chain(held)
        .map(|(d, spelling)| {
            let what = match &d.kind {
                Kind::PageWaitsFor { name } => format!("{} is answered as {name}", d.tool),
                Kind::MayBeMissing { field } => format!("{} may lack {field}", d.tool),
                Kind::RefusedWithout { field } => format!("{} wants {field}", d.tool),
                Kind::OtherKind { field, told, does } => {
                    format!("{} {field} is {told}, not {does}", d.tool)
                }
                Kind::KindRefused { field, told, takes } => {
                    format!("{} {field} is {told}, checked as {takes}", d.tool)
                }
                Kind::ValueRefused { field, value, .. } => {
                    format!("{} {field} may be {value}, which is refused", d.tool)
                }
                Kind::NoSuchValue { field, value, .. } => {
                    format!("{} {field} is never {value}", d.tool)
                }
                Kind::NoSuchTool { instead } => {
                    format!("no tool {} [{}]", d.tool, instead.as_deref().unwrap_or("-"))
                }
                Kind::NothingRuns { run_instead, .. } => {
                    format!(
                        "nothing runs {} [{}]",
                        d.tool,
                        run_instead.as_deref().unwrap_or("-")
                    )
                }
                Kind::FieldNotDescribed {
                    field,
                    has_default,
                    described_instead,
                } => format!(
                    "{} {} {field} [{}]",
                    d.tool,
                    if *has_default { "reads" } else { "needs" },
                    described_instead.as_deref().unwrap_or("-")
                ),
            };
            format!(
                "{what} {}:{} {}:{}{spelling}",
                d.described.file, d.described.line, d.run.file, d.run.line
            )
        })
        .collect()
}

/// No difference, nothing left open, and `agree` tools the same at both ends.
#[track_caller]
pub(super) fn silent(found: &Compared, agree: usize) {
    assert!(found.differences.is_empty(), "{:#?}", found.differences);
    assert!(found.not_compared.is_empty(), "{:#?}", found.not_compared);
    assert_eq!(found.agree, agree, "{found:#?}");
}

/// A line about a tool that a person or the reviewer has to look at.
pub(super) fn is_open(line: &str) -> bool {
    line.starts_with("Can't tell") || line.starts_with("Likely a fault")
}

/// No difference, and the reason for each tool that was not compared.
#[track_caller]
pub(super) fn open(found: &Compared) -> Vec<String> {
    assert!(found.differences.is_empty(), "{:#?}", found.differences);
    found
        .not_compared
        .iter()
        .map(|n| format!("{}: {}", n.tool, n.reason))
        .collect()
}

#[test]
fn both_ends_that_say_the_same_are_silent() {
    silent(&with(BOTH), 2);
}

#[test]
fn a_tool_that_is_run_under_another_spelling_is_a_difference() {
    let found = with(&BOTH.replace("\"get_order\"", "\"getOrder\""));
    assert_eq!(
        lines(&found),
        ["nothing runs get_order [getOrder] src/tools.ts:3 src/loop.ts:18 spelling"]
    );
}

#[test]
fn a_tool_that_was_renamed_at_one_end_is_a_difference() {
    let found = with(&BOTH.replace("\"get_order\"", "\"load_order\""));
    assert_eq!(
        lines(&found),
        ["nothing runs get_order [load_order] src/tools.ts:3 src/loop.ts:18"]
    );
}

#[test]
fn a_tool_nobody_wrote_the_code_for_is_a_difference() {
    let found = with(
        r#"
  const handlers = { get_order: (a) => orders.load(a.orderId) };
  const handler = handlers[name];
  if (!handler) throw new Error("unknown tool");
  return handler(args);
"#,
    );
    assert_eq!(
        lines(&found),
        ["nothing runs refund_order [-] src/tools.ts:8 src/loop.ts:18"]
    );
}

#[test]
fn a_field_the_model_is_not_told_about_is_a_difference() {
    let found = with(&BOTH.replace("orders.load(args.orderId)", "orders.load(args.id)"));
    assert_eq!(
        lines(&found),
        ["get_order needs id [orderId] src/tools.ts:3 src/loop.ts:18"]
    );
    assert_eq!(found.agree, 1);
}

#[test]
fn a_field_in_another_spelling_is_marked_as_such() {
    let found = with(&BOTH.replace("orders.load(args.orderId)", "orders.load(args.order_id)"));
    assert_eq!(
        lines(&found),
        ["get_order needs order_id [orderId] src/tools.ts:3 src/loop.ts:18 spelling"]
    );
}

#[test]
fn a_field_that_is_handed_on_is_a_difference_only_beside_a_described_one_nobody_reads() {
    let wrong = with(&BOTH.replace(
        "orders.load(args.orderId)",
        "db.order.findFirst({ where: { id: args.id } })",
    ));
    assert_eq!(
        lines(&wrong),
        ["get_order needs id [orderId] src/tools.ts:3 src/loop.ts:18"]
    );
    let open_end = with(&BOTH.replace(
        "orders.load(args.orderId)",
        "db.order.findMany({ where: { id: args.orderId, note: args.note }, take: args.limit })",
    ));
    assert_eq!(
        open(&open_end),
        ["get_order: the code hands `limit` on, which the description does not have, and may do without it, in src/loop.ts:18"]
    );
}

#[test]
fn a_needed_field_nobody_reads_is_the_other_end_only_when_the_code_shows_all_it_reads() {
    let wrong = with(&BOTH.replace("args.amount", "args.total"));
    assert_eq!(
        lines(&wrong),
        ["refund_order needs total [amount] src/tools.ts:8 src/loop.ts:19"]
    );
    // What gets the arguments as a whole may read the amount.
    for all in ["audit(args)", "audit({ ...args })", "queue.last = args"] {
        let run = BOTH.replace("args.amount);", "args.total);").replace(
            "case \"refund_order\":",
            &format!("case \"refund_order\": {all};"),
        );
        assert_eq!(open(&with(&run)).len(), 1, "{all}");
    }
}

#[test]
fn a_handler_beside_its_description_is_held_against_its_fields() {
    let tool = |field: &str| {
        format!(
            r#"export const tools = [{{ name: "get_order", input_schema: {{ type: "object", properties: {{ orderId: {{ type: "string" }} }}, required: ["orderId"] }}, handler: async ({{ {field} }}) => orders.load({field}) }}];
for (const block of response.content) {{
  if (block.type === "tool_use") tools.find((tool) => tool.name === block.name).handler(block.input);
}}"#
        )
    };
    let wrong = compared(&[("src/tools.ts", &tool("id"))]);
    assert_eq!(
        lines(&wrong),
        ["get_order needs id [orderId] src/tools.ts:1 src/tools.ts:1"]
    );
    silent(&compared(&[("src/tools.ts", &tool("orderId"))]), 1);
}

#[test]
fn a_name_through_a_constant_agrees() {
    let found = compared(&[
        ("src/names.ts", r#"export const REFUND = "refund_order";"#),
        ("src/tools.ts", TOOLS),
        (
            "src/loop.ts",
            &looped(&BOTH.replace("case \"refund_order\"", "case REFUND")).replace(
                "import { client }",
                "import { REFUND } from \"./names\";\nimport { client }",
            ),
        ),
    ]);
    silent(&found, 2);
}

#[test]
fn a_tool_of_the_provider_needs_no_code() {
    let tools = TOOLS.replace(
        "export const tools = [",
        "export const tools = [\n  { type: \"web_search_20250305\", name: \"web_search\" },",
    );
    let found = compared(&[("src/tools.ts", &tools), ("src/loop.ts", &looped(BOTH))]);
    silent(&found, 2);
}

#[test]
fn a_field_the_code_can_do_without_is_silent() {
    for load in [
        "orders.load(args.orderId, { limit: args.limit ?? 10 })",
        "orders.load(args.orderId, args.verbose ? 1 : 0)",
        "args.archived ? archive.load(args.orderId) : orders.load(args.orderId)",
        "orders.load(args.orderId, args.page || 1)",
    ] {
        // The note is read as well. A described field that nobody reads is another matter.
        let load = format!("[{load}, args.note]");
        silent(&with(&BOTH.replace("orders.load(args.orderId)", &load)), 2);
    }
}

#[test]
fn a_field_the_code_adds_itself_is_silent() {
    let run = BOTH.replace(
        "orders.load(args.orderId)",
        "load({ ...args, userId: session.userId })",
    )
        + "}\nfunction load({ orderId, userId }) { return orders.of(userId).load(orderId.trim());";
    silent(&with(&run), 2);
}

#[test]
fn one_schema_for_both_ends_is_silent() {
    let tools = r#"
import { z } from "zod";
export const Order = z.object({ orderId: z.string(), note: z.string().optional() });
export const Refund = z.object({ orderId: z.string(), amount: z.number() });
export const tools = [
  { name: "get_order", input_schema: z.toJSONSchema(Order) },
  { name: "refund_order", input_schema: z.toJSONSchema(Refund) },
];
"#;
    let run = r#"
  if (name === "get_order") { const { orderId } = Order.parse(args); return orders.load(orderId); }
  if (name === "refund_order") {
    const checked = Refund.safeParse(args);
    if (!checked.success) return { error: checked.error.message };
    return payments.refund(checked.data.orderId, checked.data.amount);
  }
"#;
    let loops = looped(run).replace("{ tools }", "{ tools, Order, Refund }");
    silent(
        &compared(&[("src/tools.ts", tools), ("src/loop.ts", &loops)]),
        2,
    );
    // The twin with the fault: the description was made from the other schema.
    let wrong = tools.replace("z.toJSONSchema(Refund)", "z.toJSONSchema(Order)");
    let found = compared(&[("src/tools.ts", &wrong), ("src/loop.ts", &loops)]);
    assert_eq!(
        lines(&found),
        ["refund_order needs amount [note] src/tools.ts:7 src/loop.ts:19"]
    );
}

#[test]
fn code_that_may_run_any_name_leaves_the_tool_open() {
    let found = with(
        r#"
  if (name === "get_order") return orders.load(args.orderId);
  return plugins.get(name).execute(args);
"#,
    );
    assert_eq!(
        open(&found),
        ["refund_order: what runs is looked up by the name and is not shown in src/loop.ts:18"]
    );
}

#[test]
fn a_name_that_stands_somewhere_else_leaves_the_tool_open() {
    for other in [
        r#"export const slow = new Set(["refund_order"]);"#,
        r#"export const later = { refund_order: enqueue };"#,
    ] {
        let found = compared(&[
            ("src/tools.ts", TOOLS),
            (
                "src/loop.ts",
                &looped("  if (name === \"get_order\") return orders.load(args.orderId);"),
            ),
            ("src/other.ts", other),
        ]);
        assert_eq!(
            open(&found),
            ["refund_order: the name also stands in src/other.ts:1, where nothing is seen to run it"]
        );
    }
    // Files that run nothing: a type, a test, a text for people.
    for (path, other) in [
        (
            "src/names.ts",
            r#"export type Name = "get_order" | "refund_order";"#,
        ),
        (
            "src/loop.test.ts",
            r#"expect(run("refund_order")).toBe(1);"#,
        ),
        ("README.md", r#"Ask for "refund_order"."#),
        (
            "src/prompt.ts",
            r#"export const prompt = "Use refund_order to give money back";"#,
        ),
    ] {
        let found = compared(&[
            ("src/tools.ts", TOOLS),
            (
                "src/loop.ts",
                &looped("  if (name === \"get_order\") return orders.load(args.orderId);"),
            ),
            (path, other),
        ]);
        assert_eq!(lines(&found).len(), 1, "{path}");
    }
}

#[test]
fn without_code_that_runs_a_tool_of_the_list_nothing_is_missing() {
    // A tool that only gives the answer its shape.
    let shape = compared(&[
        ("src/tools.ts", TOOLS),
        (
            "src/shape.ts",
            r#"
const response = await client.messages.create({ tools, tool_choice: { type: "any" } });
const block = response.content.find((b) => b.type === "tool_use");
export const answer = block.input;
"#,
        ),
    ]);
    assert_eq!(
        open(&shape),
        [
            "get_order: no code we read runs a tool of its list",
            "refund_order: no code we read runs a tool of its list"
        ]
    );
    // A page that shows one of the tool calls.
    let page = compared(&[
        ("src/tools.ts", TOOLS),
        (
            "src/page.ts",
            r#"for (const block of message.content) if (block.type === "tool_use" && block.name === "get_order") setBusy(true);"#,
        ),
    ]);
    assert!(open(&page)
        .iter()
        .any(|l| l == "refund_order: no code we read runs a tool of its list"));
}

#[test]
fn a_description_that_may_have_more_fields_is_not_compared() {
    let tools = TOOLS.replace("required: [\"orderId\"] }", "additionalProperties: true }");
    let run = BOTH.replace("orders.load(args.orderId)", "orders.load(args.id)");
    let found = compared(&[("src/tools.ts", &tools), ("src/loop.ts", &looped(&run))]);
    assert_eq!(
        open(&found),
        ["get_order: the description lets the model give fields that it does not name, and the code reads `id` in src/loop.ts:18"]
    );
}

#[test]
fn two_tools_with_one_name_and_different_fields_are_not_compared() {
    let more = r#"export const old = [{ name: "get_order", input_schema: { type: "object", properties: { id: {} } } }];"#;
    let run = BOTH.replace("orders.load(args.orderId)", "orders.load(args.id)");
    let found = compared(&[
        ("src/tools.ts", TOOLS),
        ("src/old.ts", more),
        ("src/loop.ts", &looped(&run)),
    ]);
    assert_eq!(
        open(&found),
        ["get_order: two descriptions with this name have different fields, and only one has `id`, which the code reads in src/loop.ts:18"]
    );
}

#[test]
fn a_file_that_handles_tool_calls_and_is_not_read_leaves_the_tool_open() {
    let found = compared(&[
        ("src/tools.ts", TOOLS),
        (
            "src/loop.ts",
            &looped("  if (name === \"get_order\") return orders.load(args.orderId);"),
        ),
        (
            "worker/main.go",
            r#"if block.Type == "tool_use" { run(block) }"#,
        ),
        ("worker/other.go", "package main"),
    ]);
    assert_eq!(
        open(&found),
        ["refund_order: a file that handles tool calls, in a language that is not read in worker/main.go:1"]
    );
}

#[test]
fn leftovers_are_notes_and_no_difference() {
    let run = BOTH.replace(
        "default:",
        "case \"old_export\": return exporter.run(args.orderId);\n    default:",
    );
    let found = with(&run);
    silent(&found, 2);
    let notes: Vec<&str> = found.notes.iter().map(|n| n.tool.as_str()).collect();
    assert_eq!(notes, ["old_export"]);
}

#[test]
fn the_operator_reads_each_result_in_one_line() {
    let run = BOTH
        .replace("\"get_order\"", "\"getOrder\"")
        .replace("args.amount", "args.total");
    assert_eq!(
        with(&run).lines(),
        [
            "`refund_order` needs `total` in src/loop.ts:19. Its description in src/tools.ts:8 has no such field, but `amount`, which the code does not read.",
            "For a person to decide: `get_order` is described in src/tools.ts:3 and nothing runs it. src/loop.ts:18 runs another tool of its list, and `getOrder`, which is not described. The two names differ only in spelling.",
        ]
    );
}

#[test]
fn a_repository_without_tools_compares_nothing() {
    assert_eq!(compared(&[("a.ts", "export {}")]), Compared::default());
}

#[test]
fn a_choice_or_an_earlier_call_of_a_tool_is_no_second_description() {
    let wrong = BOTH.replace("orders.load(args.orderId)", "orders.load(args.id.trim())");
    let looped = looped(&wrong).replace(
        "messages, tools }",
        r#"messages: [{ role: "assistant", tool_calls: [{ id: "1", type: "function", function: { name: "get_order", arguments: "{}" } }] }], tools, tool_choice: { type: "function", function: { name: "get_order" } } }"#,
    );
    let found = compared(&[("src/tools.ts", TOOLS), ("src/loop.ts", &looped)]);
    assert_eq!(
        lines(&found),
        ["get_order needs id [orderId] src/tools.ts:3 src/loop.ts:18"]
    );
}

#[test]
fn a_field_the_code_writes_into_the_arguments_is_silent() {
    for add in [
        "args.userId = session.userId;",
        "args[\"userId\"] = session.userId;",
        "Object.assign(args, { userId: session.userId });",
        "sign(args, session);",
    ] {
        let run = BOTH
            .replace("switch (name)", &format!("{add}\n  switch (name)"))
            .replace(
                "orders.load(args.orderId)",
                "orders.load(args.orderId, args.userId.trim())",
            );
        let looped = format!(
            "{}\nfunction sign(data, session) {{ data.userId = session.userId; }}\n",
            looped(&run)
        );
        silent(
            &compared(&[("src/tools.ts", TOOLS), ("src/loop.ts", &looped)]),
            2,
        );
    }
}

#[test]
fn a_case_for_two_names_that_asks_again_shows_no_fields() {
    let run = r#"
  switch (name) {
    case "get_order":
    case "refund_order":
      if (name === "refund_order") return payments.refund(args.orderId, args.amount.toFixed(2));
      return orders.load(args.orderId.trim(), args.note);
  }
"#;
    silent(&with(run), 2);
}

#[test]
fn an_agent_that_is_a_class_is_read_and_two_agents_keep_their_own_tools() {
    let agent = |class: &str, tool: &str, field: &str, read: &str| {
        format!(
            r#"
export class {class} {{
  tools = [
    {{ name: "{tool}", input_schema: {{ type: "object", properties: {{ {field}: {{}} }}, required: ["{field}"] }} }},
    {{ name: "{tool}_later", input_schema: {{ type: "object", properties: {{}} }} }},
  ];
  constructor(client, user) {{ this.client = client; this.user = user; }}
  async run(name, input) {{
    switch (name) {{
      case "{tool}": return this.first(input);
      case "{tool}_later": return JSON.stringify(input);
    }}
  }}
  async first(input) {{ return this.user.load(input.{read}.trim()); }}
  async answer(messages) {{
    const response = await this.client.messages.create({{ messages, tools: this.tools }});
    const calls = response.content.filter((b) => b.type === "tool_use");
    return Promise.all(calls.map((b) => this.run(b.name, b.input)));
  }}
}}
"#
        )
    };
    let one = agent("Orders", "get_order", "orderId", "orderId");
    let two = agent("Stock", "get_item", "itemId", "itemId");
    silent(&compared(&[("src/one.ts", &one), ("src/two.ts", &two)]), 4);
    let wrong = agent("Stock", "get_item", "itemId", "sku");
    assert_eq!(
        lines(&compared(&[("src/one.ts", &one), ("src/two.ts", &wrong)])),
        ["get_item needs sku [itemId] src/two.ts:4 src/two.ts:14"]
    );
}
