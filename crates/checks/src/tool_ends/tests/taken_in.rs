//! Tools that one function takes in one by one, lists that are joined and handed on, and tool
//! calls that pass a loop which logs, counts and saves them. Every fault has a correct twin, and
//! what is not shown must say so.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn is_quiet(files: &[(&str, &str)], agree: usize) {
    let found = compared(files);
    assert_eq!(found.lines(), [""; 0], "{files:#?}");
    assert_eq!(found.agree, agree, "{files:#?}");
}

fn is_fault(files: &[(&str, &str)], part: &str) -> Compared {
    let found = compared(files);
    let said = lines(&found);
    assert_eq!(said.len(), 1, "{files:#?}\n{:#?}", found.lines());
    assert!(said[0].contains(part), "{part}: {said:?}");
    found
}

fn is_open(files: &[(&str, &str)], part: &str) {
    let found = compared(files);
    assert_eq!(lines(&found), [""; 0], "{files:#?}");
    let said = found.lines();
    let mut said = said.iter();
    assert!(
        said.any(|l| l.contains("Can't tell") && l.contains(part)),
        "{part}: {:#?}",
        found.lines()
    );
}

const SCHEMA: &str = r#"{"type": "object", "properties": {"port": {"type": "string"}, "days": {"type": "integer"}}, "required": ["port"]}"#;

/// The loop every call goes through. `KEEP` stands for what else is done with it.
const LOOP: &str = r#"
import json
import time
from openai import OpenAI
from .registry import registry, specs, run_tool
from .store import save_call
client = OpenAI()
COUNTS = {}
def chat(messages):
    message = client.chat.completions.create(model="m", messages=messages, tools=specs()).choices[0].message
    for call in message.tool_calls or []:
        name = call.function.name
        args = json.loads(call.function.arguments)
        started = time.time()
        COUNTS[name] = COUNTS.get(name, 0) + 1
        KEEP
        result = run_tool(name, args)
        messages.append({"role": "tool", "tool_call_id": call.id, "content": result})
"#;

fn looped(keep: &str) -> String {
    LOOP.replace("KEEP", keep)
}

/// Three ways to take in a tool, with the code that runs it.
const REGISTRIES: [&str; 3] = [
    // An object for each, looked up by name.
    r#"
import json
class Entry:
    def __init__(self, name, schema, handler):
        self.name = name
        self.schema = schema
        self.run = handler
class Registry:
    def __init__(self):
        self._tools = {}
    def register(self, name, schema, handler):
        self._tools[name] = Entry(name=name, schema=schema, handler=handler)
registry = Registry()
register = registry.register
def specs():
    return [{"type": "function", "function": {"name": e.name, "parameters": e.schema}} for e in registry._tools.values()]
def run_tool(name, args):
    entry = registry._tools.get(name)
    if not entry:
        return json.dumps({"error": f"Unknown tool: {name}"})
    return entry.run(args)
"#,
    // A dict for each.
    r#"
TOOLS = {}
registry = None
def register(name, schema, handler):
    TOOLS[name] = {"schema": schema, "call": handler}
def specs():
    return [{"type": "function", "function": {"name": n, "parameters": t["schema"]}} for n, t in TOOLS.items()]
def run_tool(name, args):
    return TOOLS[name]["call"](args)
"#,
    // Two tables.
    r#"
HANDLERS = {}
SCHEMAS = []
registry = None
def register(name, schema, handler):
    HANDLERS[name] = handler
    SCHEMAS.append({"type": "function", "function": {"name": name, "parameters": schema}})
def specs():
    return SCHEMAS
def run_tool(name, args):
    handler = HANDLERS.get(name)
    if handler is None:
        raise ValueError(name)
    return handler(args)
"#,
];

/// The two tools as they are taken in, with the field that the first one reads.
fn tides(key: &str) -> String {
    format!(
        r#"
from .registry import register
def tides(args):
    return fetch(args["{key}"].strip(), args.get("days", 3))
register("tides", {SCHEMA}, tides)
register(name="winds", schema={SCHEMA}, handler=lambda args: fetch(args["port"].strip(), args.get("days")))
"#
    )
}

#[test]
fn a_function_that_takes_in_each_tool_shows_both_ends() {
    let chat = looped("pass");
    for registry in REGISTRIES {
        let files = |tools: &'static str| {
            [
                ("app/registry.py", registry),
                ("app/chat.py", chat.as_str()),
                ("app/tides.py", tools),
            ]
        };
        is_quiet(&files(tides("port").leak()), 2);
        is_fault(&files(tides("harbour").leak()), "tides needs harbour");
    }
}

#[test]
fn a_decorator_of_the_code_takes_in_a_tool() {
    let registry = r#"
HANDLERS = {}
SCHEMAS = []
registry = None
def tool(name, schema):
    def wrap(fn):
        HANDLERS[name] = fn
        SCHEMAS.append({"type": "function", "function": {"name": name, "parameters": schema}})
        return fn
    return wrap
def specs():
    return SCHEMAS
def run_tool(name, args):
    return HANDLERS[name](**args)
"#;
    let chat = looped("pass");
    let run = |parameter: &str| {
        format!(
            "from .registry import tool\n@tool(\"tides\", {SCHEMA})\ndef tides({parameter}, days=3):\n    return fetch({parameter}.strip(), days)\n"
        )
    };
    let files = |tools: &'static str| {
        [
            ("app/registry.py", registry),
            ("app/chat.py", chat.as_str()),
            ("app/tides.py", tools),
        ]
    };
    is_quiet(&files(run("port").leak()), 1);
    is_fault(&files(run("harbour").leak()), "tides needs harbour");
}

/// A description with a name of its own, taken in under `name`.
fn named(name: &str) -> String {
    let tool = |own: &str, name: &str| {
        format!(
            "{}_TOOL = {{\"name\": \"{own}\", \"parameters\": {SCHEMA}}}\nregister(\"{name}\", {}_TOOL, lambda args: fetch(args[\"port\"].strip(), args.get(\"days\")))\n",
            own.to_uppercase(),
            own.to_uppercase()
        )
    };
    format!(
        "from .registry import register\n{}{}",
        tool("tides", name),
        tool("winds", "winds")
    )
}

#[test]
fn a_tool_taken_in_under_another_name_than_the_model_gets_is_a_fault() {
    let chat = looped("pass");
    let as_is = REGISTRIES[1].replace(
        r#"{"name": n, "parameters": t["schema"]}"#,
        r#"t["schema"]"#,
    );
    let anew = REGISTRIES[1].replace(
        r#"{"name": n, "parameters": t["schema"]}"#,
        r#"{**t["schema"], "name": n}"#,
    );
    let files = |registry: &'static str, tools: &'static str| {
        [
            ("app/registry.py", registry),
            ("app/chat.py", chat.as_str()),
            ("app/tides.py", tools),
        ]
    };
    let (as_is, anew): (&'static str, &'static str) = (as_is.leak(), anew.leak());
    is_quiet(&files(as_is, named("tides").leak()), 2);
    is_fault(
        &files(as_is, named("get_tides").leak()),
        "nothing runs tides",
    );
    // The model gets the name it is taken in under.
    is_quiet(&files(anew, named("get_tides").leak()), 2);
}

#[test]
fn a_loop_that_logs_counts_and_saves_a_call_hides_nothing() {
    let good: &'static str = tides("port").leak();
    let bad: &'static str = tides("harbour").leak();
    let files = |chat: &'static str, tools: &'static str| {
        [
            ("app/registry.py", REGISTRIES[0]),
            ("app/chat.py", chat),
            ("app/tides.py", tools),
        ]
    };
    for keep in [
        "save_call(call.id, name, args, time.time() - started)",
        "db.tool_runs.insert({\"name\": name, \"args\": args})",
        "session.history.append((name, args))",
        "bus.send(name, json.dumps(args))",
    ] {
        let chat = looped(keep).leak();
        is_quiet(&files(chat, good), 2);
        is_fault(&files(chat, bad), "tides needs harbour");
    }
    // These may give the arguments other keys before the tool gets them.
    for keep in [
        "args = checked(name, args)",
        "normalize_args(name, args)",
        "complete(args)",
    ] {
        is_open(&files(looped(keep).leak(), bad), "tides");
    }
}

const JS_SCHEMA: &str = r#"{ type: "object", properties: { port: { type: "string" }, days: { type: "number" } }, required: ["port"] }"#;

const JS_LOOP: &str = r#"
import OpenAI from "openai";
import { definitions, runTool } from "./tools/index.js";
const client = new OpenAI();
export async function chat(messages, session) {
  const answer = await client.chat.completions.create({ model: "m", messages, tools: definitions });
  for (const call of answer.choices[0].message.tool_calls ?? []) {
    const name = call.function.name;
    let args = {};
    try { args = JSON.parse(call.function.arguments || "{}"); } catch (e) { console.error(e); }
    KEEP
    const result = await runTool(name, args);
    messages.push({ role: "tool", tool_call_id: call.id, content: JSON.stringify(result) });
  }
}
"#;

fn js_loop(keep: &str) -> String {
    JS_LOOP.replace("KEEP", keep)
}

fn js_tides(key: &str) -> String {
    format!(
        "export const tides = {{ name: \"tides\", description: \"t\", parameters: {JS_SCHEMA}, execute: async ({{ {key}, days = 3 }}) => load({key}.trim(), days) }};"
    )
}

#[test]
fn a_list_of_objects_looked_up_in_a_map_made_from_it_shows_both_ends() {
    let kept = [
        "",
        "session.log.push({ name, args, at: Date.now() });",
        "metrics.increment(\"tool\", { name });",
        "await store.saveCall(session.id, name, args);",
        "socket.send(JSON.stringify({ name, args }));",
        "const saved = await db.insert(toolRuns).values({ name, args });",
    ];
    let ways = [
        (
            "new Map(tools.map((tool) => [tool.name, tool]))",
            "byName.get(name)?.execute(args)",
        ),
        (
            "Object.fromEntries(tools.map((tool) => [tool.name, tool.execute]))",
            "byName[name](args)",
        ),
        (
            "tools",
            "byName.find((tool) => tool.name === name).execute(args)",
        ),
    ];
    let given = [
        "({ name, description, parameters }) => ({ type: \"function\", function: { name, description, parameters } })",
        "({ execute, ...spec }) => ({ type: \"function\", function: spec })",
    ];
    for (n, keep) in kept.into_iter().enumerate() {
        let (made, run) = ways[n % ways.len()];
        let index = format!(
            "import {{ tides }} from \"./tides.js\";\nexport const tools = [tides, {{ name: \"stop\", description: \"s\", parameters: {{ type: \"object\", properties: {{}} }}, execute: async () => halt() }}];\nconst byName = {made};\nexport const definitions = tools.map({});\nexport const runTool = async (name, args) => {run};",
            given[n % given.len()]
        );
        let chat = js_loop(keep);
        let (good, bad) = (js_tides("port"), js_tides("harbour"));
        let files = |tides| {
            [
                ("src/tools/index.js", index.as_str()),
                ("src/chat.js", chat.as_str()),
                ("src/tools/tides.js", tides),
            ]
        };
        is_quiet(&files(&good), 2);
        is_fault(&files(&bad), "tides needs harbour");
    }
    let chat = js_loop("args = await complete(name, args);");
    let index = "import { tides } from \"./tides.js\";\nexport const tools = [tides];\nexport const definitions = tools;\nexport const runTool = async (name, args) => tools.find((tool) => tool.name === name).execute(args);";
    is_open(
        &[
            ("src/tools/index.js", index),
            ("src/chat.js", &chat),
            ("src/tools/tides.js", &js_tides("harbour")),
        ],
        "tides",
    );
}

/// One file with a list of one tool and the code that picks it by `case`.
fn js_part(tool: &str, case: &str) -> String {
    format!(
        "export const {tool}Tools = [{{ type: \"function\", function: {{ name: \"{tool}\", description: \"t\", parameters: {JS_SCHEMA} }} }}];\nexport async function {tool}Run(name, args) {{\n  switch (name) {{\n    case \"{case}\": return load(args.port.trim(), args.days ?? 3);\n    default: throw new Error(\"no \" + name);\n  }}\n}}"
    )
}

#[test]
fn lists_that_are_joined_and_handed_on_are_one_list() {
    let imports = "import { tidesTools, tidesRun } from \"./tides.js\";\nimport { windsTools, windsRun } from \"./winds.js\";\n";
    let picked = [
        // The list, and how the code finds out whose tool it is.
        (
            "[...tidesTools, ...windsTools]",
            "if (tidesTools.some((tool) => tool.function.name === name)) return tidesRun(name, args);\n  return windsRun(name, args);",
        ),
        (
            "tidesTools.concat(windsTools)",
            "if (new Set(tidesTools.map((tool) => tool.function.name)).has(name)) return tidesRun(name, args);\n  return windsRun(name, args);",
        ),
        (
            "[...tidesTools, ...windsTools].filter((tool) => isEnabled(tool))",
            "return { tides: tidesRun, winds: windsRun }[name](name, args);",
        ),
    ];
    let chat = js_loop("await store.saveCall(name, args);");
    let winds = js_part("winds", "winds");
    for (list, run) in picked {
        let index = format!("{imports}export const definitions = {list};\nexport async function runTool(name, args) {{\n  {run}\n}}");
        let (good, bad) = (js_part("tides", "tides"), js_part("tides", "get_tides"));
        let files = |tides| {
            [
                ("src/tools/index.js", index.as_str()),
                ("src/chat.js", chat.as_str()),
                ("src/tools/tides.js", tides),
                ("src/tools/winds.js", winds.as_str()),
            ]
        };
        is_quiet(&files(&good), 2);
        is_fault(&files(&bad), "nothing runs tides");
    }
}

#[test]
fn joined_lists_of_python_are_one_list() {
    let part = |tool: &str, case: &str| {
        format!(
            "{}_TOOLS = [{{\"type\": \"function\", \"function\": {{\"name\": \"{tool}\", \"parameters\": {SCHEMA}}}}}]\ndef run_{tool}(name, args):\n    if name == \"{case}\":\n        return fetch(args[\"port\"].strip(), args.get(\"days\"))\n    raise ValueError(name)\n",
            tool.to_uppercase()
        )
    };
    let index = "from .tides import TIDES_TOOLS, run_tides\nfrom . import winds\nregistry = None\nTOOLS = TIDES_TOOLS + winds.WINDS_TOOLS\nWINDS = {t[\"function\"][\"name\"] for t in winds.WINDS_TOOLS}\ndef specs():\n    return TOOLS\ndef run_tool(name, args):\n    if any(t[\"function\"][\"name\"] == name for t in TIDES_TOOLS):\n        return run_tides(name, args)\n    if name in WINDS:\n        return winds.run_winds(name, args)\n    return f\"no {name}\"\n";
    let chat = looped("save_call(name, args)");
    let winds = part("winds", "winds");
    let (good, bad) = (part("tides", "tides"), part("tides", "get_tides"));
    let files = |tides| {
        [
            ("app/registry.py", index),
            ("app/chat.py", chat.as_str()),
            ("app/tides.py", tides),
            ("app/winds.py", winds.as_str()),
        ]
    };
    is_quiet(&files(&good), 2);
    is_fault(&files(&bad), "nothing runs tides");
}

#[test]
fn a_dict_that_takes_over_some_entries_of_a_tool_is_the_tool() {
    let source = |given: &str, key: &str| {
        format!(
            r#"
import json, anthropic
def tides(args):
    return fetch(args["{key}"].strip(), args.get("days", 3))
TOOLS = [{{"name": "tides", "description": "t", "input_schema": {SCHEMA}, "handler": tides}}]
BY_NAME = {{t["name"]: t for t in TOOLS}}
def chat(messages):
    answer = anthropic.Anthropic().messages.create(model="m", messages=messages, tools=[{given} for t in TOOLS])
    for block in answer.content:
        if block.type == "tool_use":
            print(block.name, block.input)
            db.save(block.id, block.name, json.dumps(block.input))
            BY_NAME[block.name]["handler"](block.input)
"#
        )
    };
    for given in [
        r#"{k: t[k] for k in ("name", "description", "input_schema")}"#,
        r#"{k: v for k, v in t.items() if k != "handler"}"#,
    ] {
        is_quiet(&[("app/a.py", &source(given, "port"))], 1);
        is_fault(
            &[("app/a.py", &source(given, "harbour"))],
            "tides needs harbour",
        );
    }
    // What is not followed is compared as it is written, and says so.
    let other = source(r#"{k: changed(v) for k, v in t.items()}"#, "port");
    let found = compared(&[("app/a.py", &other)]);
    assert_eq!((found.agree, found.as_written.len()), (1, 1));
}
