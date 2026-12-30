//! Code that runs tools in JavaScript and TypeScript.

use super::{ends, run_in, runs};

/// The loop around the Anthropic SDK, with `body` run for each tool call `block`.
fn anthropic(body: &str) -> String {
    format!(
        r#"
export async function loop(client, messages) {{
  const response = await client.messages.create({{ messages, tools }});
  const results = [];
  for (const block of response.content) {{
    if (block.type !== "tool_use") continue;
    {body}
    results.push({{ type: "tool_result", tool_use_id: block.id, content: JSON.stringify(result) }});
  }}
  return results;
}}
"#
    )
}

/// The loop around OpenAI's chat completions, with `body` run for each `call`.
fn openai(body: &str) -> String {
    format!(
        r#"
export async function loop(client, messages) {{
  const response = await client.chat.completions.create({{ messages, tools }});
  for (const call of response.choices[0].message.tool_calls ?? []) {{
    {body}
    messages.push({{ role: "tool", tool_call_id: call.id, content: JSON.stringify(result) }});
  }}
}}
"#
    )
}

#[test]
fn a_switch_on_the_name_runs_the_tool_of_each_case() {
    let found = run_in(&anthropic(
        r#"
let result;
switch (block.name) {
  case "get_order": result = await db.load(block.input.orderId); break;
  case "refund_order": { const { orderId, reason = "none" } = block.input; result = `${orderId} ${reason}`; break; }
  default: throw new Error(`no tool ${block.name}`);
}
"#,
    ));
    assert_eq!(
        found,
        ["get_order(orderId!)", "refund_order(orderId!, reason?)"]
    );
}

#[test]
fn branches_on_the_name_run_the_tools_they_name() {
    let found = run_in(&openai(
        r#"
const args = JSON.parse(call.function.arguments);
let result;
if (call.function.name === "get_order") { result = args.orderId.trim(); }
else if (call.function.name === "find_order" || "search_orders" === call.function.name) { result = args["query"].trim(); }
"#,
    ));
    assert_eq!(
        found,
        [
            "get_order(orderId!)",
            "find_order(query!)",
            "search_orders(query!)"
        ]
    );
}

#[test]
fn a_function_call_of_the_responses_api_is_a_tool_call() {
    let found = run_in(
        r#"
for (const item of response.output) {
  if (item.type === "function_call" && item.name === "get_order") {
    const { orderId } = JSON.parse(item.arguments);
    input.push({ type: "function_call_output", call_id: item.call_id, output: load[0] + orderId });
  }
}
"#,
    );
    assert_eq!(found, ["get_order(orderId!)"]);
}

#[test]
fn a_table_of_functions_runs_its_keys_across_files() {
    let found = ends(&[
        (
            "src/handlers.ts",
            r#"
import { refund } from "./refund";
const getOrder = async ({ orderId, limit = 5 }) => `${orderId} ${limit}`;
export const handlers = {
  get_order: getOrder,
  "refund_order": refund,
  async ship_order(args) { return args.address.street; },
};
"#,
        ),
        (
            "src/refund.ts",
            r#"export async function refund(input: { orderId: string; reason?: string }) { return input.orderId.trim() + input.reason; }"#,
        ),
        (
            "src/loop.ts",
            &format!(
                "import {{ handlers }} from \"./handlers\";\n{}",
                openai("const result = await handlers[call.function.name as keyof typeof handlers](JSON.parse(call.function.arguments));")
            ),
        ),
    ]);
    assert_eq!(
        runs(&found),
        [
            "get_order(limit?, orderId!)",
            "refund_order(orderId!, reason?)",
            "ship_order(address!)"
        ]
    );
}

#[test]
fn a_map_and_a_table_of_objects_with_their_code_are_tables() {
    let found = run_in(&anthropic(
        r#"
const byName = new Map([["get_order", (args) => args.orderId.trim()]]);
const more = { ship_order: { label: "Ship", run: (args) => args.address.trim() } };
const result = byName.get(block.name)?.(block.input) ?? more[block.name].run(block.input);
"#,
    ));
    assert_eq!(found, ["get_order(orderId!)", "ship_order(address!)"]);
}

#[test]
fn the_name_and_the_arguments_are_followed_into_the_function_that_runs_them() {
    let found = ends(&[
        (
            "src/run.ts",
            r#"
import { NAMES } from "./names";
export async function runTool(name: string, input: any) {
  switch (name) {
    case NAMES.order: return load(input.orderId);
    case "refund_order": return refund(input);
  }
}
const load = (id: string) => id.trim();
function refund({ orderId, amount }: { orderId: string; amount?: number }) { return orderId.trim() + amount; }
"#,
        ),
        (
            "src/names.ts",
            r#"export const NAMES = { order: "get_order" };"#,
        ),
        (
            "src/loop.ts",
            &format!(
                "import {{ runTool }} from \"./run\";\n{}",
                anthropic("const result = await runTool(block.name, block.input);")
            ),
        ),
    ]);
    assert_eq!(
        runs(&found),
        ["get_order(orderId!)", "refund_order(amount?, orderId!)"]
    );
}

#[test]
fn a_tool_call_that_is_picked_from_a_list_or_mapped_is_followed() {
    let found = run_in(
        r#"
const uses = response.content.filter((b): b is ToolUseBlock => b.type === "tool_use");
const results = await Promise.all(uses.map(async (use) => {
  const { name, input } = use;
  if (name === "get_order") return { type: "tool_result", tool_use_id: use.id, content: input.orderId.trim() };
}));
const one = other.content.find((b) => b.type === "tool_use");
if (one.name === "ship_order") ship(one.input.address.street);
"#,
    );
    assert_eq!(found, ["get_order(orderId!)", "ship_order(address!)"]);
}

#[test]
fn arguments_checked_by_a_schema_need_its_required_fields() {
    let found = run_in(&format!(
        "import {{ z }} from \"zod\";\nconst Order = z.object({{ orderId: z.string(), note: z.string().optional() }});\n{}",
        anthropic(
            r#"
let result;
if (block.name === "get_order") { const args = Order.parse(block.input); result = args.orderId; }
"#
        )
    ));
    assert_eq!(found, ["get_order(note?, orderId!)"]);
}

#[test]
fn a_field_the_code_can_do_without_says_so() {
    let found = run_in(&anthropic(
        r#"
const args = block.input;
let result;
if (block.name === "a") {
  result = [args.b ?? 1, args.c || 2, args.d?.e, args.f ? 1 : 2, args.g === undefined, args.h && args.h.i];
  if (args.j) result = args.j.k;
  if (!args.l) return "say which";
  if (!args.m) throw new Error("m is missing");
}
"#,
    ));
    assert_eq!(found, ["a(b?, c?, d?, f?, g?, h?, j?, l?, m!)"]);
}

#[test]
fn a_field_that_goes_to_code_that_is_not_read_is_handed_on() {
    let found = run_in(&anthropic(
        r#"
let result;
if (block.name === "a") {
  result = await prisma.order.findMany({ where: { id: block.input.id }, take: block.input.limit });
  await prisma.audit(block.input.first, block.input.second);
}
"#,
    ));
    assert_eq!(found, ["a(first!, id~, limit~, second~)"]);
}

#[test]
fn a_field_the_code_adds_itself_is_not_read_from_the_model() {
    let found = run_in(&anthropic(
        r#"
let result;
if (block.name === "a") result = await load({ ...block.input, userId: session.user.id });
"#,
    ) .replace("export async function loop", "const load = ({ orderId, userId }) => orderId.trim() + userId.trim();\nexport async function loop"));
    assert_eq!(found, ["a(orderId!)"]);
}

#[test]
fn code_that_runs_whatever_the_name_says_runs_any_name() {
    for body in [
        "const result = await registry.get(block.name)(block.input);",
        "const result = await mcp.callTool({ name: block.name, arguments: block.input });",
        "const result = await this[block.name](block.input);",
        "const { run } = await import(`./tools/${block.name}`); const result = await run(block.input);",
        "const tool = tools.find((t) => t.name === block.name); const result = await tool.execute(block.input);",
        "const result = await handleElsewhere(block);",
        "const table = { a: (x) => x.y, ...others }; const result = await table[block.name](block.input);",
    ] {
        let found = run_in(&anthropic(body));
        assert!(found.contains(&"any name".to_string()), "{body}: {found:?}");
    }
}

#[test]
fn a_name_that_is_only_written_down_is_no_run_of_any_name() {
    let found = run_in(&anthropic(
        r#"
console.log("tool", block.name, block.input);
logger.info({ name: block.name, args: block.input }, "tool");
counts[block.name] = (counts[block.name] ?? 0) + 1;
const label = { a: "Looking", b: "Refunding" }[block.name];
let result;
if (block.name === "a") result = block.input.x.y;
"#,
    ));
    assert_eq!(found, ["a(x!)"]);
}

#[test]
fn a_page_that_shows_a_tool_call_runs_nothing() {
    let found = runs(&ends(&[(
        "src/Message.tsx",
        r#"
export function Message({ message }) {
  return message.content.map((block) => {
    if (block.type !== "tool_use") return null;
    if (block.name === "get_order") return <OrderCard id={block.input.orderId} />;
    return <Spinner />;
  });
}
"#,
    )]));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_name_of_something_else_is_no_tool_call() {
    let found = run_in(
        r#"
switch (user.name) { case "Ada": greet(user.input.x.y); }
if (file.name === "get_order") open(file.input.orderId.trim());
"#,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_file_that_cannot_be_read_is_named() {
    let deep = format!("const a = {}1{};", "(".repeat(4000), ")".repeat(4000));
    let found = ends(&[
        ("src/deep.ts", &deep),
        ("src/a.vue", "<script>if (block.name === 'x') {}</script>"),
    ]);
    let files: Vec<&str> = found.unread.iter().map(|u| u.place.file.as_str()).collect();
    assert_eq!(files, ["src/deep.ts"]);
}

#[test]
fn code_that_looks_at_the_name_and_never_at_the_arguments_only_shows_it() {
    let found = run_in(
        r#"
for (const block of message.content) {
  if (block.type === "tool_use" && block.name === "get_order") setBusy(true);
}
"#,
    );
    assert_eq!(found, ["get_order()", "shows only"]);
}

#[test]
fn a_check_that_turns_every_other_name_away_leaves_the_rest_to_one_tool() {
    let one = run_in(&anthropic(
        r#"if (block.name !== "get_order") continue; const result = block.input.orderId.trim();"#,
    ));
    assert_eq!(one, ["get_order(orderId!)"]);
    // With a second name the rest runs for both.
    let two = run_in(&anthropic(
        r#"
if (block.name !== "get_order" && block.name !== "find_order") continue;
const result = block.input.orderId.trim();
"#,
    ));
    assert_eq!(two, ["get_order(orderId!)", "find_order(orderId!)"]);
}

#[test]
fn arguments_that_are_read_in_a_try_or_by_a_function_are_followed() {
    let found = run_in(&openai(
        r#"
const parse = (text) => { try { return JSON.parse(text); } catch { return {}; } };
let args;
try { args = JSON.parse(call.function.arguments); } catch { args = {}; }
const result = call.function.name === "get_order" ? args.orderId.trim() : "";
if (call.function.name === "ship_order") ship(parse(call.function.arguments).address.street);
"#,
    ));
    assert_eq!(found, ["get_order(orderId!)", "ship_order(address!)"]);
}

#[test]
fn a_type_that_lets_a_field_be_missing_is_believed() {
    let found = ends(&[
        (
            "src/types.ts",
            "export interface Search { query: string; page?: number }\nexport type Sort = { by?: string };",
        ),
        (
            "src/loop.ts",
            &format!(
                "import type {{ Search, Sort }} from \"./types\";\n{}",
                anthropic(
                    r#"
let result;
if (block.name === "search") {
  const args = block.input as Search;
  const { by } = block.input as Sort;
  result = args.query.trim() + args.page + by;
}
"#
                )
            ),
        ),
    ]);
    assert_eq!(runs(&found), ["search(by?, page?, query!)"]);
}

#[test]
fn a_function_of_the_repository_shows_whether_it_needs_what_it_gets() {
    let found = run_in(&format!(
        r#"
function load(id: string, limit = 10, sort?: string, note, tag) {{ return id + limit + sort + note.x + (tag ?? ""); }}
{}"#,
        anthropic(
            r#"
let result;
const a = block.input;
if (block.name === "a") result = load(a.id, a.limit, a.sort, a.note, a.tag);
"#
        )
    ));
    assert_eq!(found, ["a(id!, limit?, note!, sort?, tag?)"]);
}

#[test]
fn a_name_that_gets_another_field_in_each_branch_is_no_field_of_all() {
    let found = run_in(&anthropic(
        r#"
let result;
if (block.name === "a") result = block.input.b;
else if (block.name === "c") { result = block.input.d; audit(result.e); }
"#,
    ));
    // The one of its own branch is.
    assert_eq!(found, ["a(b~)", "c(d!)"]);
}
