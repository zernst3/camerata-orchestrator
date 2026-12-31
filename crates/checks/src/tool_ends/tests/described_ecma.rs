//! Descriptions in JavaScript and TypeScript.

use super::{described, described_in, ends, lists};

#[test]
fn a_tool_for_anthropic_is_described_by_its_input_schema() {
    let found = described_in(
        r#"
const tools = [{
  name: "get_order",
  description: "Look up an order",
  input_schema: {
    type: "object",
    properties: { orderId: { type: "string" }, note: { type: "string" } },
    required: ["orderId"],
  },
}];
"#,
    );
    assert_eq!(found, ["get_order(note?, orderId) by code"]);
}

#[test]
fn a_tool_for_openai_is_described_under_function_or_flat() {
    let found = described_in(
        r#"
const chat = [{ type: "function", function: {
  name: "get_order",
  parameters: { type: "object", properties: { orderId: { type: "string" } }, required: ["orderId"] },
} }];
const responses = [{
  type: "function", name: "refund_order", strict: true,
  parameters: { type: "object", properties: { amount: { type: "number" } }, required: ["amount"], additionalProperties: false },
}];
"#,
    );
    assert_eq!(
        found,
        ["get_order(orderId) by code", "refund_order(amount) by code"]
    );
}

#[test]
fn a_tool_without_fields_has_a_whole_empty_list() {
    let found = described_in(
        r#"
const tools = [
  { name: "list_orders", input_schema: { type: "object", properties: {} } },
  { name: "list_shops", input_schema: { type: "object" } },
  { type: "function", function: { name: "list_users" } },
];
"#,
    );
    assert_eq!(
        found,
        [
            "list_orders() by code",
            "list_shops() by code",
            "list_users() by code"
        ]
    );
}

#[test]
fn a_schema_that_allows_or_hides_more_fields_is_not_whole() {
    let found = described_in(
        r#"
const tools = [
  { name: "a", input_schema: { type: "object", properties: { x: {} }, additionalProperties: true } },
  { name: "b", input_schema: { type: "object", properties: { x: {}, ...shared } } },
  { name: "c", input_schema: { type: "object", properties: { x: {} }, anyOf: [{ required: ["y"] }] } },
  { name: "d", input_schema: buildSchema() },
  { name: "e", input_schema: { type: "object", properties: { [key]: {} } } },
];
"#,
    );
    assert_eq!(
        found,
        [
            // It says so itself: that is a whole description.
            "a(x?) by code",
            "b(x?, ...) by code",
            "c(x?, ...) by code",
            "d(...) by code",
            "e(...) by code"
        ]
    );
}

#[test]
fn a_required_field_that_the_properties_do_not_name_counts_as_described() {
    let found = described_in(
        r#"const tools = [{ name: "a", input_schema: { type: "object", properties: {}, required: ["x"] } }];"#,
    );
    assert_eq!(found, ["a(x) by code"]);
}

#[test]
fn names_schemas_and_tools_are_followed_across_files() {
    let found = ends(&[
        (
            "src/names.ts",
            r#"export const GET_ORDER = "get_order"; export const Names = { refund: "refund_order" } as const;"#,
        ),
        (
            "src/order.ts",
            r#"
import { GET_ORDER } from "./names";
const schema = { type: "object", properties: { orderId: { type: "string" } }, required: ["orderId"] } as const;
export const getOrderTool = { name: GET_ORDER, input_schema: schema };
"#,
        ),
        (
            "src/tools.ts",
            r#"
import { getOrderTool } from "./order";
import { Names } from "./names";
export const orderTools = [getOrderTool];
export const allTools = [...orderTools, { name: Names.refund, input_schema: { type: "object", properties: {} } }];
"#,
        ),
    ]);
    assert_eq!(
        described(&found),
        ["get_order(orderId) by code", "refund_order() by code"]
    );
    assert_eq!(
        lists(&found),
        [vec!["get_order"], vec!["get_order", "refund_order"]]
    );
}

#[test]
fn zod_schemas_are_read_through_the_functions_that_turn_them_into_a_description() {
    let found = ends(&[(
        "a.ts",
        r#"
import { z } from "zod";
import { zodToJsonSchema } from "zod-to-json-schema";
const Order = z.object({ orderId: z.string(), note: z.string().optional(), limit: z.number().default(10) });
const Refund = Order.extend({ amount: z.number() }).strict();
const tools = [
  { name: "get_order", input_schema: z.toJSONSchema(Order) },
  { name: "refund_order", input_schema: zodToJsonSchema(Refund) as Tool.InputSchema },
  { name: "tag_order", input_schema: z.toJSONSchema(z.object({ tag: z.string() }).passthrough()) },
  { name: "find_order", input_schema: z.toJSONSchema(Order.or(Refund)) },
];
"#,
    )]);
    assert_eq!(
        described(&found),
        [
            "get_order(limit?, note?, orderId) by code",
            "refund_order(amount, limit?, note?, orderId) by code",
            "tag_order(tag, ...) by code",
            "find_order(...) by code"
        ]
    );
}

#[test]
fn the_helpers_of_both_sdks_describe_a_tool_and_keep_the_code_beside_it() {
    let found = described_in(
        r#"
import { z } from "zod";
import { zodFunction, zodResponsesFunction } from "openai/helpers/zod";
import { betaZodTool } from "@anthropic-ai/sdk/helpers/beta/zod";
import { betaTool } from "@anthropic-ai/sdk/helpers/beta/json-schema";
const Order = z.object({ orderId: z.string() });
const tools = [
  zodFunction({ name: "get_order", parameters: Order }),
  zodFunction({ name: "refund_order", parameters: Order, function: refund }),
  zodResponsesFunction({ name: "ship_order", parameters: Order }),
  betaZodTool({ name: "pack_order", description: "", inputSchema: Order, run: ({ orderId }) => pack(orderId) }),
  betaTool({ name: "send_order", description: "", inputSchema: { type: "object", properties: { a: {} } }, run: ({ b }) => b.c }),
];
"#,
    );
    assert_eq!(
        found,
        [
            "get_order(orderId) by code",
            "refund_order(orderId) by itself()",
            "ship_order(orderId) by code",
            "pack_order(orderId) by itself(orderId!)",
            "send_order(a?) by itself(b!)"
        ]
    );
}

#[test]
fn a_hand_written_object_with_its_code_keeps_the_name_in_step_and_not_the_fields() {
    let found = described_in(
        r#"
const tools = [
  { name: "a", input_schema: { type: "object", properties: { orderId: {} } }, handler: async ({ id }) => load(id) },
  { name: "b", input_schema: { type: "object", properties: { orderId: {} } }, execute: async (ctx, args) => ctx.db.load(args.orderId) },
  { name: "c", input_schema: { type: "object", properties: { orderId: {} } }, format: (x) => x.y },
];
for (const block of response.content) if (block.type === "tool_use") tools.find((t) => t.name === block.name).handler(block.input);
"#,
    );
    assert_eq!(
        found,
        [
            "a(orderId?) by itself(id!)",
            "b(orderId?) by itself(orderId!)",
            "c(orderId?) by ?"
        ]
    );
}

#[test]
fn a_tool_with_a_type_of_the_provider_is_run_elsewhere() {
    let found = described_in(
        r#"
const tools = [
  { type: "web_search_20250305", name: "web_search", max_uses: 3 },
  { type: "custom", name: "get_order", input_schema: { type: "object", properties: {} } },
  { type: "bash_20250124", name: "bash" },
  { type: "namespace", name: "crm", description: "", tools: [
    { type: "function", name: "find_customer", parameters: { type: "object", properties: {} } },
  ] },
];
"#,
    );
    assert_eq!(
        found,
        [
            "web_search() by elsewhere",
            "get_order() by code",
            "bash() by code, name set by the provider",
            "find_customer() by code"
        ]
    );
}

#[test]
fn objects_that_only_look_like_a_tool_are_none() {
    let found = described_in(
        r#"
const routes = [{ name: "orders", parameters: ["id"] }];
const people = [{ name: "Ada", type: "function" }];
const form = { name: "get_order", schema: { type: "object", properties: {} } };
const mail = [{ name: "welcome", parameters: { user: "Ada" } }];
"#,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_name_that_is_made_at_run_time_is_named_as_not_read() {
    let found = ends(&[(
        "a.ts",
        r#"const make = (area) => [{ name: `find_${area}`, input_schema: { type: "object", properties: {} } }];"#,
    )]);
    assert!(found.described.is_empty());
    assert_eq!(found.unread.len(), 1, "{:?}", found.unread);
    assert!(found.unread[0].reason.contains("name"));
}

#[test]
fn tests_and_built_code_describe_nothing() {
    let tool =
        r#"const tools = [{ name: "a", input_schema: { type: "object", properties: {} } }];"#;
    let found = ends(&[("src/tools.test.ts", tool), ("dist/tools.js", tool)]);
    assert!(found.described.is_empty());
}
