//! `{ name, description, inputSchema }`, the form of the Model Context Protocol, in an app that
//! has no such server.

use super::compare_ecma::compared;

fn counted(tool: &str, list: &str) -> (usize, usize, usize) {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
const TOOLS = {{ tides: {tool} }};
export async function turn(messages: any[]) {{
  const answer = await new Anthropic().messages.create({{ model: "m", max_tokens: 9, messages, tools: {list} }});
  for (const block of answer.content) if (block.type === "tool_use") {{
    switch (block.name) {{ case "tides": look(block.input.port.trim()); break; }}
  }}
}}
"#
    );
    let found = compared(&[("a.ts", &source)]);
    (
        found.differences.len(),
        found.not_compared.len(),
        found.agree,
    )
}

fn tool(name: &str, field: &str) -> String {
    format!(
        r#"{{ {name} description: "d", inputSchema: {{ type: "object", properties: {{ {field}: {{ type: "string" }} }}, required: ["{field}"] }} }}"#
    )
}

const NAME: &str = r#"name: "tides","#;
const LISTS: [&str; 2] = [
    "Object.values(TOOLS)",
    "Object.values(TOOLS).map((one) => ({ name: one.name, description: one.description, input_schema: one.inputSchema }))",
];

#[test]
fn it_is_read_there_as_well() {
    for list in LISTS {
        assert_eq!(counted(&tool(NAME, "port"), list), (0, 0, 1), "{list}");
        assert_eq!(counted(&tool(NAME, "harbour"), list), (1, 0, 0), "{list}");
    }
}

/// An example in a page about an API has a title, and code that copies the tools of a server from
/// one form into another has no name of its own.
#[test]
fn what_no_model_can_call_is_no_tool() {
    for name in [r#"name: "Tides of a port","#, "name: remote.name,"] {
        assert_eq!(
            counted(&tool(name, "harbour"), LISTS[0]),
            (0, 0, 0),
            "{name}"
        );
    }
}
