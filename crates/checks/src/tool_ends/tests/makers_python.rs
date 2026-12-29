//! Tools in a style of the code's own in Python: a function under a decorator, a class for each
//! tool, an object that holds its code, and a class of the app that carries a tool call. Every
//! fault has a correct twin that looks like it, and what is not shown must say so.

use super::compare_ecma::{compared, lines};
use super::described_in_python;

fn is_quiet(source: &str) {
    let found = compared(&[("app/a.py", source)]);
    assert_eq!(found.lines(), [""; 0], "{source}");
    assert!(found.agree > 0, "{source}");
}

fn is_fault(source: &str, part: &str) {
    let found = compared(&[("app/a.py", source)]);
    let said = lines(&found);
    assert_eq!(said.len(), 1, "{source}\n{:#?}", found.lines());
    assert!(said[0].contains(part), "{part}: {said:?}");
}

fn is_open(source: &str) {
    let found = compared(&[("app/a.py", source)]);
    assert_eq!(lines(&found), [""; 0], "{source}");
    let said = found.lines();
    assert!(said.iter().any(|l| l.contains("Can't tell")), "{said:#?}");
}

const SCHEMA: &str = r#"{"type": "object", "properties": {"term": {"type": "string"}, "size": {"type": "integer"}}, "required": ["term"]}"#;

/// The loop that hands a tool call to the class of its name.
const LOOP: &str = r#"
import anthropic
client = anthropic.Anthropic()
tools = [Search()]
def answer(messages):
    response = client.messages.create(model="m", max_tokens=9, messages=messages, tools=[t.to_dict() for t in tools])
    for block in response.content:
        if block.type == "tool_use":
            tool = {t.name: t for t in tools}[block.name]
            tool.execute(**block.input)
"#;

fn class_of_attributes(run: &str) -> String {
    format!(
        r#"
class Search(Tool):
    name = "search"
    description = "s"
    input_schema = {SCHEMA}
{run}
{LOOP}"#
    )
}

fn class_to_base(run: &str) -> String {
    format!(
        r#"
class Search(Tool):
    def __init__(self):
        super().__init__(name="search", description="s", input_schema={SCHEMA})
{run}
{LOOP}"#
    )
}

#[test]
fn a_class_for_each_tool_is_a_tool() {
    let good = "    def execute(self, term, size=5):\n        return find(term.strip(), size)";
    let bad = good.replace("term", "query");
    for made in [class_of_attributes, class_to_base] {
        is_quiet(&made(good));
        is_fault(&made(&bad), "query");
        is_open(&made(
            "    def execute(self, **kwargs):\n        return self.engine.find(kwargs)",
        ));
    }
    // A class with a name and no schema is none.
    let other =
        "class Job:\n    name = \"search\"\n    def execute(self, query):\n        return query\n";
    assert_eq!(described_in_python(other), [""; 0]);
}

const CARRIED: &str = r#"
import json
from openai import OpenAI
from enum import Enum
TOOLS = [{"type": "function", "function": {"name": "search", "parameters": {"type": "object", "properties": {"term": {"type": "string"}}, "required": ["term"]}}}, {"type": "function", "function": {"name": "stop", "parameters": {"type": "object", "properties": {}}}}]
class Command(str, Enum):
    Search = "search"
    Stop = "stop"
class ToolCall:
    def __init__(self, name: str, args: dict, id: str):
        self.name = name
        self.args = args
        self.id = id
class Step:
    def __init__(self, query: ToolCall):
        self.query = query
client = OpenAI()
def ask(messages):
    text = client.chat.completions.create(model="m", messages=messages, tools=TOOLS)
    return [Step(ToolCall(**item)) for item in load(text)]
def run(step: Step):
    if step.query.name == Command.Search:
        return find(**step.query.args)
    if step.query.name == Command.Stop:
        return halt()
def find(term):
    return index[term.strip()]
"#;

#[test]
fn a_class_of_the_app_carries_a_tool_call() {
    is_quiet(CARRIED);
    let renamed = CARRIED
        .replace("def find(term)", "def find(query)")
        .replace("term.strip()", "query.strip()");
    is_fault(&renamed, "query");
    is_fault(
        &CARRIED.replace("Search = \"search\"", "Search = \"find\""),
        "search",
    );
    // Where the arguments go is not shown.
    is_open(&CARRIED.replace(
        "return find(**step.query.args)",
        "return engine.go(step.query.args)",
    ));
}

#[test]
fn the_arguments_as_a_text_hide_no_field() {
    let with = |line: &str| {
        CARRIED.replace(
            "        return find(**step",
            &format!("        {line}\n        return find(**step"),
        )
    };
    for line in [
        "print(json.dumps(step.query.args))",
        "seen = {\"action\": step.query.name}; seen[\"args\"] = step.query.args; print(seen)",
        "output_callback(step.query.args)",
    ] {
        let source = with(line);
        is_quiet(&source);
        is_fault(
            &source
                .replace("def find(term)", "def find(query)")
                .replace("term.strip()", "query.strip()"),
            "query",
        );
    }
}
