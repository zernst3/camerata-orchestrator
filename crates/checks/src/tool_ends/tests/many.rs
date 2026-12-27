//! Many tools in one file. The work grows with the square of their number at most, counted in
//! steps and not in seconds.

use super::ends;
use crate::ends_shared::steps::at_most_squared;
use crate::tool_ends::compare::compare;

/// Lines made for tool 0, 1, 2 and so on.
fn each(count: usize, line: impl Fn(usize) -> String) -> String {
    (0..count).map(line).collect()
}

/// `count` tools and the code that runs them. All agree.
#[track_caller]
fn agree(count: usize, path: &str, described: String, run: String) {
    let found = compare(&ends(&[(path, &format!("{described}\n{run}"))]));
    assert_eq!(found.agree, count, "{:?}", found.lines());
}

fn ecma(count: usize, run: &str) {
    let tools = each(count, |i| {
        format!("  {{ type: \"function\", function: {{ name: \"tool_{i}\", parameters: {{ type: \"object\", properties: {{ a: {{ type: \"string\" }} }}, required: [\"a\"] }} }} }},\n")
    });
    let run = format!(
        r#"
export async function answer(message) {{
  for (const call of message.tool_calls) {{
    const args = JSON.parse(call.function.arguments);
{run}
  }}
}}
"#
    );
    let described = format!(
        "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst tools = [\n{tools}];\nclient.chat.completions.create({{ tools }});\n"
    );
    agree(count, "a.ts", described, run);
}

fn python(count: usize, run: &str) {
    let tools = each(count, |i| {
        format!("    {{\"type\": \"function\", \"function\": {{\"name\": \"tool_{i}\", \"parameters\": {{\"type\": \"object\", \"properties\": {{\"a\": {{\"type\": \"string\"}}}}, \"required\": [\"a\"]}}}}}},\n")
    });
    let run = format!(
        r#"
def answer(message):
    for call in message.tool_calls:
        args = json.loads(call.function.arguments)
{run}
"#
    );
    let described = format!(
        "import json\nfrom openai import OpenAI\nclient = OpenAI()\ntools = [\n{tools}]\nclient.chat.completions.create(tools=tools)\n"
    );
    agree(count, "a.py", described, run);
}

#[test]
fn a_switch_with_many_tools() {
    at_most_squared(25, |count| {
        let cases = each(count, |i| {
            format!("      case \"tool_{i}\": load_{i}(args.a); break;\n")
        });
        ecma(
            count,
            &format!("    switch (call.function.name) {{\n{cases}    }}"),
        );
    });
}

/// 200 tools in one `switch` and in one chain are a few million steps, not more than a machine
/// does in the time of a page load.
#[test]
fn two_hundred_tools_in_one_switch_and_in_one_chain() {
    let cases = each(200, |i| {
        format!("      case \"tool_{i}\": load_{i}(args.a); break;\n")
    });
    let switch = format!("    switch (call.function.name) {{\n{cases}    }}");
    let chain = each(200, |i| {
        let word = if i == 0 { "if" } else { "elif" };
        format!("        {word} call.function.name == \"tool_{i}\":\n            load_{i}(args[\"a\"])\n")
    });
    let steps = crate::ends_shared::steps::of(|| {
        ecma(200, &switch);
        python(200, &chain);
    });
    assert!(steps < 20_000_000, "{steps}");
}

#[test]
fn a_chain_of_else_if_with_many_tools() {
    at_most_squared(25, |count| {
        let chain = each(count, |i| {
            let word = if i == 0 { "if" } else { " else if" };
            format!("{word} (call.function.name === \"tool_{i}\") {{ load_{i}(args.a); }}")
        });
        ecma(count, &chain);
    });
}

#[test]
fn one_if_after_another_with_many_tools() {
    at_most_squared(25, |count| {
        let ifs = each(count, |i| {
            format!(
                "    if (call.function.name === \"tool_{i}\") {{ load_{i}(args.a); continue; }}\n"
            )
        });
        ecma(count, &ifs);
    });
}

#[test]
fn a_function_for_each_of_many_tools() {
    at_most_squared(25, |count| {
        let cases = each(count, |i| {
            format!("      case \"tool_{i}\": run_{i}(args); break;\n")
        });
        let functions = each(count, |i| {
            format!("function run_{i}(args) {{ args.b = args.a.trim(); load(args.a, args.b); }}\n")
        });
        let run = format!("    switch (call.function.name) {{\n{cases}    }}\n  }}\n}}\n{functions}\nfunction unused() {{\n  {{");
        ecma(count, &run);
    });
}

#[test]
fn a_chain_of_elif_with_many_tools() {
    at_most_squared(25, |count| {
        let chain = each(count, |i| {
            let word = if i == 0 { "if" } else { "elif" };
            format!("        {word} call.function.name == \"tool_{i}\":\n            load_{i}(args[\"a\"])\n")
        });
        python(count, &chain);
    });
}

#[test]
fn a_match_with_many_tools() {
    at_most_squared(25, |count| {
        let cases = each(count, |i| {
            format!("            case \"tool_{i}\":\n                args[\"b\"] = args[\"a\"].strip()\n                load_{i}(args[\"a\"], args[\"b\"])\n")
        });
        python(
            count,
            &format!("        match call.function.name:\n{cases}"),
        );
    });
}

#[test]
fn one_if_after_another_in_python_with_many_tools() {
    at_most_squared(25, |count| {
        let ifs = each(count, |i| {
            format!("        if call.function.name == \"tool_{i}\":\n            load_{i}(args[\"a\"])\n            continue\n")
        });
        python(count, &ifs);
    });
}

#[test]
fn tables_of_many_functions() {
    at_most_squared(25, |count| {
        let rows = each(count, |i| {
            format!("  tool_{i}: (args) => load_{i}(args.a),\n")
        });
        let run = format!("    handlers[call.function.name](args);\n  }}\n}}\nconst handlers = {{\n{rows}}};\nfunction unused() {{\n  {{");
        ecma(count, &run);
        let rows = each(count, |i| format!("    \"tool_{i}\": run_{i},\n"));
        let functions = each(count, |i| {
            format!("def run_{i}(args):\n    load(args[\"a\"])\n")
        });
        let run = format!(
            "        HANDLERS[call.function.name](args)\n{functions}\nHANDLERS = {{\n{rows}}}\n"
        );
        python(count, &run);
    });
}
