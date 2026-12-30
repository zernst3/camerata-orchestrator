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
        "import { cart } from \"./cart\";\nconst byName = Object.fromEntries(cart.map((tool) => { return [tool.definition.name, tool]; }));",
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

/// A list of objects with their code under `key`, and how `call` runs them.
fn by_object(key: &str, before: &str, call: &str) -> Vec<String> {
    let cart = format!(
        r#"export const cart = [
  {{
    definition: {{
      name: "add",
      input_schema: {{ type: "object", properties: {{ count: {{ type: "integer" }} }}, required: ["count"] }},
    }},
    {key}: async (args) => put(args.count),
  }},
];
"#
    );
    let main = chat(
        "cart.map((tool) => tool.definition)",
        &format!("import {{ cart }} from \"./cart\"; {before}"),
        call,
    );
    let answer = "TOOL add\nPICKED AT cart.js:4\nCALLED AT main.js:8\nNOT CONVERTED\nREADS count needed AT cart.js:7\n";
    left(&[("cart.js", &cart), ("main.js", &main)], answer)
}

#[test]
fn an_object_must_have_the_key_that_is_called() {
    let table =
        "const byName = Object.fromEntries(cart.map((tool) => { return [tool.definition.name, tool]; }));";
    let straight = "await byName[block.name].execute(block.input);";
    let good = by_object("execute", table, straight);
    assert!(good.is_empty(), "{good:?}");
    let bad = by_object("handler", table, straight);
    assert!(!bad.is_empty(), "{bad:?}");
    // The code of the object is taken out before the call.
    let table = "const byName = new Map(cart.map((tool) => { return [tool.definition.name, tool.execute]; }));";
    let taken = "const run = byName.get(block.name); await run(block.input);";
    let good = by_object("execute", table, taken);
    assert!(good.is_empty(), "{good:?}");
    let bad = by_object("handler", table, taken);
    assert!(!bad.is_empty(), "{bad:?}");
}

#[test]
fn a_function_needs_the_whole_name_of_its_tool() {
    let tool = |name: &str| {
        format!("{{ name: \"{name}\", input_schema: {{ type: \"object\", properties: {{ count: {{ type: \"integer\" }} }}, required: [\"count\"] }} }}")
    };
    let run = |tools: &[&str], function: &str, name: &str| {
        let tools: Vec<String> = tools.iter().map(|name| tool(name)).collect();
        let main = chat(
            &format!("[{}]", tools.join(", ")),
            "import * as cart from \"./cart\";",
            &format!("const run = cart[{name}]; await run(block.input);"),
        );
        let code =
            format!("export function {function}({{ count }}) {{\n  return put(count);\n}}\n");
        let answer = "TOOL add_item\nPICKED AT cart.js:1\nCALLED AT main.js:8\nNOT CONVERTED\nREADS count needed AT cart.js:1\n";
        let all = left(&[("cart.js", &code), ("main.js", &main)], answer);
        all.into_iter()
            .filter(|line| line.contains("`add_item`"))
            .collect::<Vec<_>>()
    };
    let same = "camel(block.name)";
    let good = run(&["add_item"], "addItem", same);
    assert!(good.is_empty(), "{good:?}");
    // Two tools have these words: whose is it?
    let two = run(&["add_item", "add-item"], "addItem", same);
    assert!(opens(&two), "{two:?}");
    for other in ["add", "addItemLater", "do_add_item"] {
        let open = run(&["add_item"], other, same);
        assert!(opens(&open), "{other}: {open:?}");
    }
    // The app puts this word before the name itself.
    let made = run(&["add_item"], "do_add_item", "`do_${block.name}`");
    assert!(made.is_empty(), "{made:?}");
}

#[test]
fn a_function_that_is_registered_may_be_called_by_any_key() {
    let main = chat(
        "[{ name: \"add\", input_schema: { type: \"object\", properties: { count: { type: \"integer\" } }, required: [\"count\"] } }]",
        "import { entries } from \"./cart\";",
        "await entries.get(block.name).run(block.input);",
    );
    let cart = "export const entries = new Map();
const register = (name, tool) => entries.set(name, make(tool));
register(\"add\", (args) => put(args.count));
";
    let answer = "TOOL add\nPICKED AT cart.js:3\nCALLED AT main.js:8\nNOT CONVERTED\nREADS count needed AT cart.js:3\n";
    let good = left(&[("cart.js", cart), ("main.js", &main)], answer);
    assert!(good.is_empty(), "{good:?}");
}

#[test]
fn a_test_of_a_part_of_the_name_must_be_one_the_name_passes() {
    let run = |test: &str| {
        let main = chat(
            "[{ name: \"add_item\", input_schema: { type: \"object\", properties: { count: { type: \"integer\" } }, required: [\"count\"] } }]",
            "",
            &format!("if ({test}) put(block.input.count);"),
        );
        let answer = "TOOL add_item\nPICKED AT main.js:8\nCALLED AT main.js:8\nNOT CONVERTED\nREADS count needed AT main.js:8\n";
        left(&[("main.js", &main)], answer)
    };
    for test in [
        "block.name.startsWith(\"add\")",
        "block.name.endsWith(\"_item\")",
    ] {
        let good = run(test);
        assert!(good.is_empty(), "{test}: {good:?}");
    }
    for test in [
        "block.name.endsWith(\"add\")",
        "block.name.split(\"_\")[0] === \"add\"",
    ] {
        let open = run(test);
        assert!(opens(&open), "{test}: {open:?}");
    }
}

#[test]
fn an_object_under_another_name_must_have_the_key_too() {
    let main = chat(
        "[{ name: \"add\", input_schema: { type: \"object\", properties: { count: { type: \"integer\" } }, required: [\"count\"] } }]",
        "import { table } from \"./cart\";",
        "await wrap(table)[block.name].run(block.input);",
    );
    let run = |key: &str| {
        let cart = format!("const addTool = {{ {key}: (args) => put(args.count) }};\nexport const table = {{ add: addTool }};\n");
        let answer = "TOOL add\nPICKED AT cart.js:2\nCALLED AT main.js:8\nNOT CONVERTED\nREADS count needed AT cart.js:1\n";
        left(&[("cart.js", &cart), ("main.js", &main)], answer)
    };
    let good = run("run");
    assert!(good.is_empty(), "{good:?}");
    let bad = run("handle");
    assert!(opens(&bad), "{bad:?}");
}
