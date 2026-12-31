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
