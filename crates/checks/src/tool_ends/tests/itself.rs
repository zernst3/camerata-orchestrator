//! Tools that are classes or are made by a function, in all the ways their description is written.

use super::compare_ecma::compared;

const CLASSES: &str = r#"import OpenAI from "openai";
abstract class Tool {
  abstract name: string;
  abstract description: string;
  abstract parameters: Record<string, unknown>;
  abstract execute(args: any): Promise<string>;
}
class ReadFile extends Tool {
  name = "read_file";
  description = "a";
  parameters = { type: "object", properties: { path: { type: "string" } }, required: ["path"] };
  async execute(args: any) { return read(args.path); }
  toToolDefinition() { return { type: "function", function: { name: this.name, description: this.description, parameters: this.parameters } }; }
}
class Find extends Tool {
  name = "find";
  description = "a";
  parameters = { type: "object", properties: { query: { type: "string" } }, required: ["query"] };
  async execute(args: any) { return find(args.FIELD); }
  toToolDefinition() { return { type: "function", function: { name: this.name, description: this.description, parameters: this.parameters } }; }
}
const tools: any[] = [new ReadFile(), new Find()];
export async function turn(messages: any[]) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools: tools.map((t) => t.toToolDefinition()), messages });
  for (const call of reply.choices[0].message.tool_calls) {
    const tool = tools.find((t) => t.name === call.function.name);
    messages.push(await tool.execute(JSON.parse(call.function.arguments)));
  }
}
"#;

const MADE: &str = r#"import OpenAI from "openai";
function make(spec: any, run: any) {
  return { name: spec.name, description: spec.description, parameters: spec.parameters, execute: run };
}
const tools: any[] = [
  make({ name: "read_file", description: "a", parameters: { type: "object", properties: { path: { type: "string" } }, required: ["path"] } }, async (args: any) => read(args.path)),
  make({ name: "find", description: "a", parameters: { type: "object", properties: { query: { type: "string" } }, required: ["query"] } }, async (args: any) => find(args.FIELD)),
];
export async function turn(messages: any[]) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools: tools.map((t) => ({ type: "function", function: { name: t.name, description: t.description, parameters: t.parameters } })), messages });
  for (const call of reply.choices[0].message.tool_calls) {
    const tool = tools.find((t) => t.name === call.function.name);
    messages.push(await tool.execute(JSON.parse(call.function.arguments)));
  }
}
"#;

const PY_CLASSES: &str = r#"import json
from openai import OpenAI
class Tool:
    pass
class ReadFile(Tool):
    name = "read_file"
    description = "a"
    parameters = {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}
    def execute(self, args):
        return read(args["path"])
    def to_schema(self):
        return {"type": "function", "function": {"name": self.name, "description": self.description, "parameters": self.parameters}}
class Find(Tool):
    name = "find"
    description = "a"
    parameters = {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}
    def execute(self, args):
        return find(args["FIELD"])
    def to_schema(self):
        return {"type": "function", "function": {"name": self.name, "description": self.description, "parameters": self.parameters}}
TOOLS = [ReadFile(), Find()]
def turn(messages):
    reply = OpenAI().chat.completions.create(model="m", tools=[t.to_schema() for t in TOOLS], messages=messages)
    for call in reply.choices[0].message.tool_calls:
        tool = next(t for t in TOOLS if t.name == call.function.name)
        messages.append(tool.execute(json.loads(call.function.arguments)))
"#;

const PY_MADE: &str = r#"import json
from openai import OpenAI
def make(name, description, parameters, run):
    return {"name": name, "description": description, "parameters": parameters, "run": run}
def read_file(args):
    return read(args["path"])
def find_it(args):
    return find(args["FIELD"])
TOOLS = [
    make("read_file", "a", {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}, read_file),
    make("find", "a", {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}, find_it),
]
def turn(messages):
    reply = OpenAI().chat.completions.create(model="m", tools=[{"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["parameters"]}} for t in TOOLS], messages=messages)
    for call in reply.choices[0].message.tool_calls:
        tool = next(t for t in TOOLS if t["name"] == call.function.name)
        messages.append(tool["run"](json.loads(call.function.arguments)))
"#;

/// The same classes with each schema written as `form` says, which has `SCHEMA` in it.
fn with(source: &str, form: &str) -> String {
    let line = |line: &str| match line.trim().strip_prefix("parameters = ") {
        Some(schema) => form.replace("SCHEMA", schema.trim_end_matches(';')),
        None => line.to_string(),
    };
    let lines: Vec<String> = source.lines().map(line).collect();
    lines.join("\n")
}

#[test]
fn every_tool_is_read_once() {
    let set = "readonly parameters: any;\n  constructor() { super(); this.parameters = SCHEMA; }";
    let get = "  get parameters() { return SCHEMA; }";
    let py_set = "    def __init__(self):\n        self.parameters = SCHEMA";
    let py_get = "    @property\n    def parameters(self):\n        return SCHEMA";
    for (file, source) in [
        ("a.ts", CLASSES.to_string()),
        ("a.ts", with(CLASSES, set)),
        ("a.ts", with(CLASSES, get)),
        ("a.ts", MADE.to_string()),
        ("a.py", PY_CLASSES.to_string()),
        ("a.py", with(PY_CLASSES, py_set)),
        ("a.py", with(PY_CLASSES, py_get)),
        ("a.py", PY_MADE.to_string()),
    ] {
        let of = |field: &str| {
            let found = compared(&[(file, &source.replace("FIELD", field))]);
            let open = found.not_compared.len();
            (found.agree, found.differences.len(), open)
        };
        assert_eq!(of("query"), (2, 0, 0), "{source}");
        assert_eq!(of("pattern"), (1, 1, 0), "{source}");
    }
}

/// A class with all that a tool has, and fields that are made elsewhere, is said to be open.
#[test]
fn a_class_with_hidden_fields_is_not_passed_over() {
    let source = with(CLASSES, "  parameters = schemaFor(this);").replace("FIELD", "pattern");
    let found = compared(&[("a.ts", &source)]);
    let open = found.not_compared.len();
    assert_eq!((found.agree, found.differences.len(), open), (0, 0, 2));
}

/// A constructor that sets the fields only at times says nothing for certain.
#[test]
fn what_is_set_at_times_is_not_taken_for_what_it_is() {
    let set = "readonly parameters: any;\n  constructor(strict: boolean) { super(); if (strict) { this.parameters = SCHEMA; } }";
    let source = with(CLASSES, set).replace("FIELD", "pattern");
    let found = compared(&[("a.ts", &source)]);
    assert_eq!(found.differences.len(), 0, "{found:#?}");
}

/// Two fields that both ends can do without and that have no word in common may be two fields.
#[test]
fn two_unlike_optional_fields_are_no_pair() {
    let of = |described: &str, read: &str| {
        let schema = format!(
            "\"path\": {{\"type\": \"string\"}}, \"{described}\": {{\"type\": \"string\"}}"
        );
        let source = PY_MADE.replace("\"path\": {\"type\": \"string\"}", &schema);
        let source = source.replace(
            "read(args[\"path\"])",
            &format!("read(args[\"path\"], args.get(\"{read}\", \"png\"))"),
        );
        let found = compared(&[("a.py", &source.replace("FIELD", "query"))]);
        (found.differences.len(), found.not_compared.len())
    };
    assert_eq!(of("aspect", "format"), (0, 1));
    assert_eq!(of("format", "format"), (0, 0));
    assert_eq!(of("image_format", "format"), (1, 0));
}

/// A function that takes single fields fails when the model gives it another name.
#[test]
fn a_parameter_under_another_name_is_a_fault() {
    let source = PY_MADE
        .replace("def find_it(args):", "def find_it(limit=5, **rest):")
        .replace("find(args[\"FIELD\"])", "find(limit)");
    let source = source.replace(
        "(json.loads(call.function.arguments))",
        "(**json.loads(call.function.arguments))",
    );
    let source = source
        .replace("def read_file(args):", "def read_file(path):")
        .replace("args[\"path\"]", "path");
    let source = source
        .replace(", \"required\": [\"query\"]", "")
        .replace(", **rest", "");
    let found = compared(&[("a.py", &source)]);
    assert_eq!((found.agree, found.differences.len()), (1, 1), "{found:#?}");
}
