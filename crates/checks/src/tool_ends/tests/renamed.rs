//! Code that goes through all fields of a description and gives each one another name. The new
//! names stand nowhere, or in a file that says nothing about tools.

use super::compare_ecma::{compared, lines};

const PYTHON: &str = r#"
import json
from openai import OpenAI
from .send import ready
TOOLS = [{"type": "function", "function": {"name": "tides", "description": "t", "parameters": {"type": "object", "properties": {"port": {"type": "string"}}, "required": ["port"]}}}]
def chat(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=ready(TOOLS)).choices[0].message
    for call in message.tool_calls:
        args = json.loads(call.function.arguments)
        if call.function.name == "tides":
            tides(args["READ"].strip())
"#;

const SCRIPT: &str = r#"
import Anthropic from "@anthropic-ai/sdk";
import { ready } from "./send.js";
const tools = [
  { name: "tides", description: "t", input_schema: { type: "object", properties: { port: { type: "string" } }, required: ["port"] } },
];
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools: ready(tools), messages });
  for (const block of reply.content) {
    if (block.type === "tool_use" && block.name === "tides") await fetchTides(block.input.READ.trim());
  }
}
"#;

/// How many faults are certain, and how many tools are open, when the code reads `read`.
fn python(read: &str, send: &str, more: &[(&str, &str)]) -> (usize, usize) {
    let main = PYTHON.replace("READ", read);
    let mut files = vec![("app/main.py", main.as_str()), ("app/send.py", send)];
    files.extend(more);
    counted(&files)
}

fn script(read: &str, send: &str, more: &[(&str, &str)]) -> (usize, usize) {
    let main = SCRIPT.replace("READ", read);
    let mut files = vec![("src/main.js", main.as_str()), ("src/send.js", send)];
    files.extend(more);
    counted(&files)
}

fn counted(files: &[(&str, &str)]) -> (usize, usize) {
    let found = compared(files);
    (lines(&found).len(), found.not_compared.len())
}

/// The steps go through `props`, the fields of one description.
fn in_python(step: &str) -> String {
    let step = step.replace('\n', "\n        ");
    format!("from .names import NAMES\ndef ready(tools):\n    for tool in tools:\n        props = tool[\"function\"][\"parameters\"][\"properties\"]\n        {step}\n    return finish(tools)\n")
}

fn in_script(step: &str) -> String {
    format!("import {{ NAMES }} from './names.js';\nexport const ready = (tools) => finish(tools.map((tool) => {{\n  const props = tool.input_schema.properties;\n  {step}\n}}));\n")
}

#[test]
fn a_step_that_renames_every_field_leaves_the_tools_open() {
    for step in [
        "for key in list(props):\n    props[\"p_\" + key] = props.pop(key)",
        "for key, value in list(props.items()):\n    del props[key]\n    props[f\"p_{key}\"] = value",
        "for old, new in NAMES.items():\n    props[new] = props.pop(old)",
        "for key in list(props):\n    name = NAMES.get(key, key)\n    props[name] = props.pop(key)",
        "tool[\"function\"][\"parameters\"][\"properties\"] = {\"p_\" + key: value for key, value in props.items()}",
        "tool[\"function\"][\"parameters\"][\"properties\"] = {NAMES.get(key, key): props[key] for key in props}",
        "tool[\"function\"][\"parameters\"][\"properties\"] = dict((NAMES[key], value) for key, value in props.items())",
    ] {
        assert_eq!(python("p_port", &in_python(step), &[]), (0, 1), "{step}");
    }
    for step in [
        "for (const key of Object.keys(props)) { props['p_' + key] = props[key]; delete props[key]; }",
        "for (const [key, value] of Object.entries(props)) { delete props[key]; props[`p_${key}`] = value; }",
        "const renamed = Object.fromEntries(Object.entries(props).map(([key, value]) => [`p_${key}`, value]));\n  return { ...tool, input_schema: { ...tool.input_schema, properties: renamed } };",
        "const renamed = Object.entries(props).reduce((all, [key, value]) => ({ ...all, [NAMES[key] ?? key]: value }), {});\n  return withFields(tool, renamed);",
        "Object.keys(props).forEach((key) => { const name = NAMES[key] ?? key; props[name] = props[key]; });",
        "return withFields(tool, mapKeys(props, (value, key) => NAMES[key]));",
    ] {
        assert_eq!(script("p_port", &in_script(step), &[]), (0, 1), "{step}");
    }
}

#[test]
fn the_old_and_the_new_names_may_stand_in_a_file_that_says_nothing_of_tools() {
    let python_step = "for old, new in NAMES.items():\n    props[new] = props.pop(old)";
    let script_step = "for (const [from, to] of Object.entries(NAMES)) { props[to] = props[from]; delete props[from]; }";
    let list = ("app/names.py", "NAMES = {\"port\": \"harbour\"}\n");
    assert_eq!(python("harbour", &in_python(python_step), &[list]), (0, 1));
    let list = (
        "src/names.js",
        "export const NAMES = { port: 'harbour' };\n",
    );
    assert_eq!(script("harbour", &in_script(script_step), &[list]), (0, 1));
    let data = ("renames.json", "{\"port\": \"harbour\"}");
    let loaded = "import json\nNAMES = json.load(open(\"renames.json\"))\n";
    let list = ("app/names.py", loaded);
    assert_eq!(
        python("harbour", &in_python(python_step), &[list, data]),
        (0, 1)
    );
}

/// The function that renames is a helper of its own, with no word about tools.
#[test]
fn a_helper_that_renames_opens_the_tools_only_where_it_is_used_for_them() {
    let helper = "def moved(node, names):\n    return {names.get(key, key): value for key, value in node.items()}\n";
    let used = "from .helper import moved\nNAMES = load()\ndef ready(tools):\n    return finish([{**tool, \"properties\": moved(tool[\"properties\"], NAMES)} for tool in tools])\n";
    let through = "from .helper import moved\ndef ready(tools):\n    return finish([deep(tool) for tool in tools])\ndef deep(node):\n    return moved(node, {})\n";
    let other = "from .helper import moved\ndef ready(tools):\n    return finish(tools)\n";
    let rows = "from .helper import moved\ndef ship_rows(rows):\n    return [moved(row, SHORT) for row in rows]\n";
    let files = |rows| [("app/helper.py", helper), ("app/rows.py", rows)];
    assert_eq!(python("harbour", used, &files("")), (0, 1));
    assert_eq!(python("harbour", through, &files("")), (0, 1));
    assert_eq!(python("harbour", other, &files(rows)), (1, 0));
}

/// Another field of the tool is read by the name it is described with, so no rule renames them all.
/// A list still may rename one, and a rule may take a part away.
#[test]
fn a_step_is_no_excuse_where_other_fields_keep_their_names() {
    let app = |read: &str, step: &str, names: &str| {
        let main = PYTHON
            .replace(
                "\"port\": {\"type\": \"string\"}",
                "\"port\": {\"type\": \"string\"}, \"days\": {\"type\": \"integer\"}",
            )
            .replace(
                "args[\"READ\"].strip()",
                &format!("args[\"{read}\"].strip(), args.get(\"days\")"),
            );
        let send = in_python(step);
        let files = [
            ("app/main.py", main.as_str()),
            ("app/send.py", send.as_str()),
            ("app/names.json", names),
        ];
        counted(&files)
    };
    let list = "for old, new in NAMES.items():\n    props[new] = props.pop(old)";
    assert_eq!(app("harbour", list, "{}"), (1, 0));
    assert_eq!(app("harbour", list, "{\"port\": \"harbour\"}"), (0, 1));
    assert_eq!(
        app(
            "harbour",
            list,
            "[{\"from\": \"port\", \"to\": \"harbour\"}]"
        ),
        (0, 1)
    );
    assert_eq!(app("harbour", list, "{\"place\": \"harbour\"}"), (1, 0));
    let part = "for key in list(props):\n    props[key.removesuffix(\"_id\")] = props.pop(key)";
    assert_eq!(app("harbour", part, "{}"), (1, 0));
    assert_eq!(app("port_id", part, "{}"), (0, 1));
    assert_eq!(app("port", part, "{}"), (0, 0));
}

/// Copies, sorts, checks and sends on. Every name stays.
#[test]
fn a_step_that_keeps_every_name_leaves_the_tools_closed() {
    for step in [
        "for key, value in list(props.items()):\n    props[key] = cleaned(value)",
        "tool[\"function\"][\"parameters\"][\"properties\"] = {key: cleaned(value) for key, value in sorted(props.items())}",
        "tool[\"function\"][\"parameters\"][\"properties\"] = {key: props[key] for key in sorted(props)}",
        "by_name[tool[\"function\"][\"name\"]] = tool",
        "by_name = {one[\"function\"][\"name\"]: one[\"function\"] for one in tools}",
        "kinds = {value: key for key, value in KINDS.items()}",
        "tool[\"properties\"][\"port\"] = props[\"port\"]",
        "labels = [(\"* \" + key, value) for key, value in props.items()]",
    ] {
        assert_eq!(python("harbour", &in_python(step), &[]), (1, 0), "{step}");
        assert_eq!(python("port", &in_python(step), &[]), (0, 0), "{step}");
    }
    for step in [
        "for (const [key, value] of Object.entries(props)) { props[key] = cleaned(value); }\n  return tool;",
        "return withFields(tool, Object.fromEntries(Object.entries(props).map(([key, value]) => [key, cleaned(value)])));",
        "return withFields(tool, Object.keys(props).sort().reduce((all, key) => ({ ...all, [key]: props[key] }), {}));",
        "byName[tool.name] = tool; return tool;",
        "const all = new Map(tools.map((one) => [one.name, one])); return all.get(tool.name);",
        "const lines = Object.entries(props).map(([key, value]) => ['- ' + key, value].join(': ')); return withText(tool, lines);",
    ] {
        assert_eq!(script("harbour", &in_script(step), &[]), (1, 0), "{step}");
        assert_eq!(script("port", &in_script(step), &[]), (0, 0), "{step}");
    }
}

/// The names of the tools are looked up in a list.
#[test]
fn a_step_that_looks_up_the_name_of_a_tool_leaves_it_open() {
    let two = |source: &str| {
        source
            .replace("TOOLS = [", "TOOLS = [{\"type\": \"function\", \"function\": {\"name\": \"winds\", \"description\": \"w\", \"parameters\": {\"type\": \"object\", \"properties\": {}}}}, ")
            .replace("tides(args[\"READ\"].strip())", "tides(args[\"port\"].strip())\n        elif call.function.name == \"NAME\":\n            winds(args.get(\"x\"))")
            .replace("== \"tides\"", "== \"currents\"")
            .replace("NAME", "winds")
    };
    let app = |step: &str, list: &str| {
        let main = two(PYTHON);
        let send = in_python(step);
        let names = ("app/names.py", "NAMES = load(\"names.json\")\n");
        let list = ("app/names.json", list);
        counted(&[("app/main.py", &main), ("app/send.py", &send), names, list])
    };
    let right = "{\"tides\": \"currents\"}";
    let of = "tool[\"function\"]";
    for step in [
        format!("{of}[\"name\"] = NAMES.get({of}[\"name\"], {of}[\"name\"])"),
        format!("{of}[\"name\"] = NAMES[{of}[\"name\"]]"),
        format!("{of} = {{**{of}, \"name\": NAMES[{of}[\"name\"]]}}"),
    ] {
        assert_eq!(app(&step, right), (0, 1), "{step}");
        assert_eq!(app(&step, "{\"winds\": \"gusts\"}").0, 1, "{step}");
    }
    assert_eq!(app(&format!("log({of}[\"name\"])"), "{}").0, 1);
}
