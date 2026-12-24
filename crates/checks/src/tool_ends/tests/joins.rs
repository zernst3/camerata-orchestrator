//! Three ways from the name of a tool to its code that an answer may show: a description inside
//! the object that holds the code, a file with the tool's name, and an event bus.

use super::ask::left;

/// Parts of an app: what holds the tool `add`, and how it is run.
fn chat(tools: &str, before: &str, call: &str) -> String {
    format!(
        r#"import Anthropic from "@anthropic-ai/sdk";
{before}
const client = new Anthropic();
export async function answer(messages) {{
  const reply = await client.messages.create({{ model: "m", messages, tools: {tools} }});
  for (const block of reply.content) {{
    if (block.type !== "tool_use") continue;
    {call}
  }}
}}
"#
    )
}

fn opens(lines: &[String]) -> bool {
    lines.iter().any(|line| line.starts_with("Can't tell"))
}

fn differs(lines: &[String]) -> bool {
    lines
        .iter()
        .any(|line| line.starts_with("`add` needs `qty`"))
}

#[test]
fn the_name_may_stand_in_a_description_inside_the_object() {
    let cart = |field: &str, more: &str| {
        format!(
            r#"export const cart = [
  {{
    definition: {{
      name: "add",
      input_schema: {{ type: "object", properties: {{ count: {{ type: "integer" }} }}, required: ["count"] }},
    }},{more}
    execute: async (args) => put(args.{field}),
  }},
];
"#
        )
    };
    let main = chat(
        "cart.map((tool) => tool.definition)",
        "import { cart } from \"./cart\";\nconst byName = Object.fromEntries(cart.map((tool) => [tool.definition.name, tool]));",
        "await byName[block.name].execute(block.input);",
    );
    let answer = |field: &str| {
        format!("TOOL add\nPICKED AT cart.js:4\nCALLED AT main.js:9\nNOT CONVERTED\nREADS {field} needed AT cart.js:7\n")
    };
    let run = |field: &str, more: &str| {
        left(
            &[("cart.js", &cart(field, more)), ("main.js", &main)],
            &answer(field),
        )
    };
    let good = run("count", "");
    assert!(good.is_empty(), "{good:?}");
    let bad = run("qty", "");
    assert!(differs(&bad), "{bad:?}");
    // Two descriptions beside one piece of code: whose is it?
    let two = run("count", " other: { name: \"drop\" },");
    assert!(opens(&two), "{two:?}");
}

#[test]
fn the_name_may_be_that_of_the_file_that_is_loaded() {
    let tools = r#"[{ name: "add", input_schema: { type: "object", properties: { count: { type: "integer" } }, required: ["count"] } }]"#;
    let main = |folder: &str| {
        chat(
            tools,
            "",
            &format!("const {{ run }} = await import(`./{folder}/${{block.name}}.js`); await run(block.input);"),
        )
    };
    let code = |field: &str| {
        format!("export async function run({{ {field} }}) {{\n  return put({field});\n}}\n")
    };
    let answer = |file: &str, field: &str| {
        format!("TOOL add\nPICKED AT {file}:1\nCALLED AT main.js:8\nNOT CONVERTED\nREADS {field} needed AT {file}:1\n")
    };
    let run = |folder: &str, file: &str, field: &str| {
        left(
            &[(file, &code(field)), ("main.js", &main(folder))],
            &answer(file, field),
        )
    };
    let good = run("tools", "tools/add.js", "count");
    assert!(good.is_empty(), "{good:?}");
    let bad = run("tools", "tools/add.js", "qty");
    assert!(differs(&bad), "{bad:?}");
    // The file has another name, or stands in another folder.
    for (folder, file) in [("tools", "tools/put.js"), ("jobs", "tools/add.js")] {
        let open = run(folder, file, "count");
        assert!(opens(&open), "{open:?}");
    }
}

#[test]
fn the_name_may_be_a_topic_of_an_event_bus() {
    let tools = r#"[{ name: "add", input_schema: { type: "object", properties: { count: { type: "integer" } }, required: ["count"] } }]"#;
    let main = chat(
        tools,
        "import { request } from \"./bus\";",
        "await request(`tool:${block.name}`, block.input);",
    );
    let bus = "import { EventEmitter } from \"node:events\";\nexport const bus = new EventEmitter();\nexport function request(topic, input) {\n  return new Promise((done) => {\n    bus.emit(topic, input, done);\n  });\n}\n";
    let run = |on: &str, field: &str| {
        let code =
            format!("{on}, async (input, done) => {{\n  done(await put(input.{field}));\n}});\n");
        let answer = format!("TOOL add\nPICKED AT cart.js:1\nCALLED AT bus.js:5\nNOT CONVERTED\nREADS {field} needed AT cart.js:2\n");
        left(
            &[("cart.js", &code), ("bus.js", bus), ("main.js", &main)],
            &answer,
        )
    };
    let good = run("bus.on(\"tool:add\"", "count");
    assert!(good.is_empty(), "{good:?}");
    let bad = run("bus.on(\"tool:add\"", "qty");
    assert!(differs(&bad), "{bad:?}");
    // Another prefix, none, or another bus: nobody hears the call.
    for on in [
        "bus.on(\"tools:add\"",
        "bus.on(\"add\"",
        "other.on(\"tool:add\"",
    ] {
        let open = run(on, "count");
        assert!(opens(&open), "{on}: {open:?}");
    }
}
