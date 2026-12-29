//! Descriptions that go on where nobody follows them: a registry object, a cleaning step, a
//! package. They are compared as they are written, unless code on the way writes the name of the
//! field in question.

use super::compare_ecma::{compared, lines};

const WRONG_PORT: &str = "tides needs harbour [port] app/tools.py:4 app/tools.py:14";

const REGISTRY: &str = r#"
from dataclasses import dataclass
from typing import Callable, Optional

@dataclass
class ToolEntry:
    name: str
    group: str
    schema: dict
    handler: Callable
    overrides: Optional[Callable] = None

class ToolRegistry:
    def __init__(self):
        self._tools = {}

    def get_entry(self, name) -> Optional[ToolEntry]:
        return self._tools.get(name)

    def register(self, name: str, group: str, schema: dict, handler: Callable, overrides=None):
        self._tools[name] = ToolEntry(name=name, group=group, schema=schema, handler=handler, overrides=overrides)

    def definitions(self):
        return [self._definition(entry) for entry in self._tools.values()]

    @staticmethod
    def _definition(entry):
        schema = {**entry.schema, "name": entry.name}
        if entry.overrides is not None:
            more = entry.overrides()
            schema.update(more)
        return {"type": "function", "function": schema}

    def dispatch(self, name: str, args: dict, **kwargs):
        entry = self.get_entry(name)
        def invoke():
            return entry.handler(args, **kwargs)
        return invoke()

registry = ToolRegistry()
"#;

const TOOLS: &str = r#"
from .registry import registry

TIDES = {"name": "tides", "description": "t", "parameters": {"type": "object", "properties": {"port": {"type": "string"}, "days": {"type": "integer"}}, "required": ["port"]}}
WINDS = {"name": "winds", "description": "w", "parameters": {"type": "object", "properties": {"place": {"type": "string"}, "hours": {"type": "integer"}}, "required": ["place"]}}

def tides(port, days=3, callback=None):
    return fetch(port.strip(), days)

def winds(place, hours=None, unit=None):
    return blow(place.strip(), hours, unit)

registry.register(name="tides", group="sea", schema=TIDES,
    handler=lambda args, **kw: tides(port=args["PORT"], days=args.get("days"), callback=kw.get("callback")))
registry.register(name="winds", group="sea", schema=WINDS, MORE
    handler=lambda args, **kw: winds(args["PLACE"], hours=args.get("hours"), unit=args.get("unit")))
"#;

/// Nothing shows the way from the model's call to `dispatch`: it goes by `CLEAN` and a queue.
const AGENT: &str = r#"
import json
import anthropic
from .registry import registry
from . import tools
from .clean import clean
client = anthropic.Anthropic()

def chat(agent, messages):
    agent.tools = clean(registry.definitions())
    return client.messages.create(model="m", messages=messages, tools=agent.tools)

def work(queue):
    for job in queue:
        registry.dispatch(job.name, job.payload, callback=job.callback)
"#;

fn app(port: &str, place: &str, more: &str, clean: &str) -> Vec<(&'static str, String)> {
    let tools = TOOLS.replace("PORT", port).replace("PLACE", place);
    vec![
        ("app/registry.py", REGISTRY.to_string()),
        ("app/tools.py", tools.replace("MORE", more)),
        ("app/agent.py", AGENT.to_string()),
        ("app/clean.py", clean.to_string()),
    ]
}

fn said(files: &[(&'static str, String)]) -> (Vec<String>, Vec<String>) {
    let files: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let found = compared(&files);
    let all = found.lines().into_iter();
    let open = all.filter(|line| line.starts_with("Can't tell")).collect();
    (lines(&found), open)
}

/// Copies every schema and leaves out what a provider does not know.
const CLEAN: &str = r#"
def clean(tools):
    return [walk(tool) for tool in tools]
def walk(node):
    if isinstance(node, dict):
        return {key: walk(value) for key, value in node.items() if key != "nullable"}
    return [walk(one) for one in node] if isinstance(node, list) else node
"#;

#[test]
fn tools_of_a_registry_object_are_compared() {
    let (faults, open) = said(&app("port", "place", "", CLEAN));
    assert_eq!((faults.len(), open.len()), (0, 0), "{faults:?} {open:?}");
    let (faults, open) = said(&app("harbour", "place", "", CLEAN));
    assert_eq!(open, [""; 0]);
    assert_eq!(faults, [WRONG_PORT]);
}

#[test]
fn the_line_says_that_only_the_written_description_was_compared() {
    let files = app("port", "place", "", CLEAN);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let found = compared(&files);
    assert_eq!((found.agree, found.as_written.len()), (2, 2));
    let said = found.lines();
    let line = said.iter().find(|line| line.contains("as written"));
    assert!(
        line.is_some_and(
            |l| l.starts_with("2 tools were compared with their descriptions as written")
        ),
        "{said:?}"
    );
}

#[test]
fn a_field_that_code_on_the_way_writes_stays_open() {
    for more in [
        r#"        tool["function"]["parameters"]["properties"]["harbour"] = {"type": "string"}"#,
        r#"        tool["function"]["parameters"]["properties"].update({"harbour": TEXT})"#,
        r#"        rename(tool, "port", "harbour")"#,
    ] {
        let clean =
            format!("def clean(tools):\n    for tool in tools:\n{more}\n    return tools\n");
        let (faults, _) = said(&app("harbour", "place", "", &clean));
        assert_eq!(faults, [""; 0], "{more}");
        // Its old name is still in the description, and nobody reads that.
        let files = app("harbour", "place", "", &clean);
        let files: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
        let all = compared(&files).lines();
        assert!(all.iter().any(|l| l.contains("`tides`")), "{more}: {all:?}");
    }
}

#[test]
fn a_name_that_is_only_asked_for_or_typed_adds_no_field() {
    for more in [
        r#"        if "harbour" in tool["function"]["parameters"]["properties"]: continue"#,
        r#"        print(tool.get("harbour"), tool["harbour"])"#,
        r#"        show(harbour=tool)"#,
    ] {
        let clean =
            format!("def clean(tools):\n    for tool in tools:\n{more}\n    return walk(tools)\n");
        let (faults, _) = said(&app("harbour", "place", "", &clean));
        assert_eq!(faults, [WRONG_PORT], "{more}");
    }
}

#[test]
fn what_one_tool_is_given_later_leaves_the_others_closed() {
    let more = "overrides=more_of_winds,";
    let clean = format!(
        "{CLEAN}\ndef more_of_winds():\n    return {{\"parameters\": {{\"properties\": {{\"spot\": {{\"type\": \"string\"}}}}}}}}\n"
    );
    let (faults, open) = said(&app("harbour", "spot", more, &clean));
    assert_eq!(faults, [WRONG_PORT]);
    assert_eq!(open.len(), 1, "{open:?}");
    assert!(open[0].contains("`winds`") && open[0].contains("`spot`"));
}

#[test]
fn a_required_list_that_is_made_anew_settles_nothing_about_missing_fields() {
    let app = |clean: &str| {
        let main = r#"
import Anthropic from "@anthropic-ai/sdk";
import { clean } from "./clean.js";
const tools = [
  { name: "tides", description: "t", input_schema: { type: "object", properties: { port: { type: "string" }, unit: { type: "string" } }, required: ["port"] } },
];
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools: clean(tools), messages });
  for (const block of reply.content) {
    if (block.type === "tool_use" && block.name === "tides") await fetchTides(block.input.port, block.input.unit.trim());
  }
}
"#;
        let (faults, open) = said(&[
            ("src/agent.js", main.to_string()),
            ("src/clean.js", clean.to_string()),
        ]);
        (faults.len(), open.len())
    };
    let strict = "export const clean = (tools) => tools.map((tool) => {
  const copy = JSON.parse(JSON.stringify(tool));
  copy.input_schema.required = Object.keys(copy.input_schema.properties);
  return copy;
});";
    assert_eq!(app("export const clean = (tools) => tools;"), (1, 0));
    assert_eq!(app(strict), (0, 1));
}

#[test]
fn keys_that_a_loop_names_one_by_one_are_read() {
    let app = |last: &str| {
        format!(
            r#"
import json
from openai import OpenAI
TOOLS = [{{"type": "function", "function": {{"name": "tides", "description": "t", "parameters": {{"type": "object", "properties": {{"port": {{"type": "string"}}, "days": {{"type": "integer"}}, "unit": {{"type": "string"}}}}, "required": ["port", "unit"]}}}}}}]
KEYS = ("days", "{last}")
def chat(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message
    for call in message.tool_calls:
        args = json.loads(call.function.arguments)
        if call.function.name == "tides":
            tides(args["port"], **{{key: args.get(key) for key in KEYS}})
"#
        )
    };
    let quiet = compared(&[("app/a.py", &app("unit"))]);
    assert_eq!(
        (quiet.lines().len(), quiet.agree),
        (0, 1),
        "{:?}",
        quiet.lines()
    );
    let wrong = compared(&[("app/a.py", &app("units"))]);
    assert_eq!(lines(&wrong).len(), 1, "{:?}", wrong.lines());
}

#[test]
fn a_tool_taken_in_by_an_object_that_is_not_shown_is_compared() {
    let app = |read: &str| {
        format!(
            r#"
from .schemas import TIDES
def tides(args, **context):
    return fetch(args["{read}"].strip(), args.get("days"))
def check_tides():
    return bool(KEY)
def register(ctx) -> None:
    ctx.register_tool(name="tides", group="sea", schema=TIDES, check_fn=check_tides, handler=tides, needs=["KEY"])
"#
        )
    };
    let schemas = r#"TIDES = {"name": "tides", "description": "t", "parameters": {"type": "object", "properties": {"port": {"type": "string"}, "days": {"type": "integer"}}, "required": ["port"]}}"#;
    let of = |read: &str| compared(&[("app/a.py", &app(read)), ("app/schemas.py", schemas)]);
    assert_eq!(
        (lines(&of("port")).len(), of("port").agree),
        (0, 1),
        "{:?}",
        of("port").lines()
    );
    assert_eq!(
        lines(&of("harbour")),
        ["tides needs harbour [port] app/schemas.py:1 app/a.py:4"]
    );
}

/// Code gives every description one more field, and the code that takes the calls reads another.
#[test]
fn a_field_that_code_adds_to_every_tool_counts_as_described() {
    let app = |read: &str, add: &str| {
        let tools = r#"
TOOLS = [
    {"name": "tides", "description": "t", "input_schema": {"type": "object", "properties": {"port": {"type": "string"}}, "required": ["port"]}},
    {"name": "winds", "description": "w", "input_schema": {"type": "object", "properties": {"place": {"type": "string"}}, "required": ["place"]}},
]
"#;
        let main = r#"
import anthropic
from .tools import TOOLS
def chat(messages):
    answer = anthropic.Anthropic().messages.create(model="m", messages=messages, tools=TOOLS)
    for block in answer.content:
        if block.type == "tool_use":
            args = dict(block.input)
            save(args.pop("READ"))
            if block.name == "tides":
                tides(args["port"])
            elif block.name == "winds":
                winds(args["place"])
"#;
        let main = main.replace("READ", read);
        let tools = format!("{tools}{add}");
        compared(&[("app/tools.py", &tools), ("app/main.py", &main)])
    };
    let add = "for tool in TOOLS:\n    schema = tool[\"input_schema\"]\n    schema[\"properties\"][\"purpose\"] = {\"type\": \"string\"}\n    schema[\"required\"].append(\"purpose\")\n";
    let right = app("purpose", add);
    assert_eq!(
        (right.lines().len(), right.agree),
        (0, 2),
        "{:?}",
        right.lines()
    );
    let wrong = app("reason", add).lines();
    for tool in ["`tides`", "`winds`"] {
        let is_said = |line: &String| line.contains(tool) && line.contains("`purpose`");
        assert!(wrong.iter().any(is_said), "{tool}: {wrong:?}");
    }
}

/// The app writes the name of the field for something else, and no change writes both names.
#[test]
fn a_name_that_stands_beside_no_change_of_a_schema_opens_nothing() {
    for more in [
        "def report(ship):\n    return {\"harbour\": ship.home, \"size\": 3}\n",
        "HARBOUR = \"harbour\"\nlabels = {HARBOUR: ship}\n",
        "SCHEMA_WORDS = [\"port\", \"harbour\", \"place\"]\n",
        "schema = dict(kind=\"harbour\")\n",
        "schema = {harbour: 1}\n",
        "def log(tool, ship):\n    tool.note({\"harbour\": ship.home})\n",
    ] {
        let clean = format!("{CLEAN}{more}");
        let (faults, open) = said(&app("harbour", "place", "", &clean));
        assert_eq!(faults, [WRONG_PORT], "{more}: {open:?}");
    }
    // One change that writes both names may be the reason.
    let renamed =
        "def old(tool):\n    p = tool[\"properties\"]\n    move(p, \"port\", \"harbour\")\n";
    let (faults, open) = said(&app("harbour", "place", "", &format!("{CLEAN}{renamed}")));
    assert!(faults.is_empty(), "{faults:?}");
    assert!(open.iter().any(|line| line.contains("`tides`")), "{open:?}");
}
