//! A step that gives every field another name, in code that has nothing to do with tools.

use super::compare_ecma::compared;

const TOOLS: &str = r#"
import Anthropic from "@anthropic-ai/sdk";
import { send } from "./send";
const client = new Anthropic();
const tools = [{ name: "book_berth", description: "d", input_schema: { type: "object", properties: { berth: { type: "string" } }, required: ["berth"] } }];
const message = await client.messages.create({ tools: send(tools) });
for (const block of message.content) {
  if (block.type === "tool_use" && block.name === "book_berth") reserve(block.input.quay.trim());
}
"#;
const PASSES: &str = "export const send = (tools: any) => tools;";
/// The events that are counted have `properties` as well.
const EVENTS: &str = r#"
export class Counter {
  log(event: string, properties?: Record<string, unknown>) {
    this.client.emit(event, this.flat(properties));
  }
  flat(properties?: Record<string, unknown>, prefix = ""): Record<string, string | boolean> {
    const flattened: Record<string, string | boolean> = {};
    for (const [key, value] of Object.entries(properties ?? {})) {
      flattened[`${prefix}.${key}`] = String(value);
    }
    return flattened;
  }
}
"#;
const FLAT: &str = r#"
export function flat(properties: Record<string, unknown>) {
  return Object.fromEntries(Object.entries(properties).map(([key, value]) => [`p_${key}`, value]));
}
"#;
const USES_IT: &str = r#"
import { flat } from "./flat";
export const send = (tools: any) => tools.map((tool: any) => ({ ...tool, input_schema: { ...tool.input_schema, properties: flat(tool.input_schema.properties) } }));
"#;

/// How many are certain, and how many are open.
fn counted(files: &[(&str, &str)]) -> (usize, usize) {
    let found = compared(files);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn the_fields_of_an_event_are_no_fields_of_a_tool() {
    let files = [("src/a.ts", TOOLS), ("src/send.ts", PASSES)];
    assert_eq!(counted(&files), (1, 0));
    let with_events = [files[0], files[1], ("src/events.ts", EVENTS)];
    assert_eq!(counted(&with_events), (1, 0));
}

/// The same file counts as soon as code about tools hands it a description.
#[test]
fn a_file_without_a_word_about_tools_counts_through_who_calls_it() {
    let files = [
        ("src/a.ts", TOOLS),
        ("src/send.ts", USES_IT),
        ("src/flat.ts", FLAT),
    ];
    assert_eq!(counted(&files), (0, 1));
}

/// Steps in a file that also describes a tool, but which put no field of it under another name.
#[test]
fn a_position_in_a_list_and_a_file_are_no_field() {
    let used = |step: &str| {
        format!(
            r#"
export const send = (tools: any) => {{ take(tools); return tools; }};
export async function take(tools: any) {{
  const results: any = {{}};
  const pending: any[] = [];
  const made = await store.all();
  const schema = {{ properties: {{}} }};
  {step}
  return results;
}}
"#
        )
    };
    for step in [
        "pending.forEach(({ index }, position) => { results[index] = tools[position]; });",
        "for (let position = 0; position < 3; position++) results[pending[position]] = tools[position];",
        "for (const [file, html] of Object.entries(made.files)) results[`${dir}${file}`] = { content: html };",
    ] {
        let send = used(step);
        let files = [("src/a.ts", TOOLS), ("src/send.ts", send.as_str())];
        assert_eq!(counted(&files), (1, 0), "{step}");
    }
    let step = "for (const [key, one] of Object.entries(tools[0].input_schema.properties)) results[`p_${key}`] = one;";
    let send = used(step);
    let files = [("src/a.ts", TOOLS), ("src/send.ts", send.as_str())];
    assert_eq!(counted(&files), (0, 1), "{step}");
}

/// A copy of `required`, or a word about one variable, says nothing new about a tool.
#[test]
fn a_required_that_is_copied_changes_no_description() {
    let tools = TOOLS
        .replace("required: [\"berth\"]", "required: []")
        .replace("quay", "berth");
    for (step, expected) in [
        ("made.required = one.required;", (1, 0)),
        ("made.required = true;", (1, 0)),
        ("made.required = Object.keys(one.properties);", (0, 1)),
        ("made.required = one.required.concat(more);", (0, 1)),
    ] {
        let send = format!(
            "export const send = (tools: any) => finish(tools);\nexport function read(one: any, made: any) {{ {step} return made; }}"
        );
        let files = [("src/a.ts", tools.as_str()), ("src/send.ts", send.as_str())];
        assert_eq!(counted(&files), expected, "{step}");
    }
}
