//! Python tools in a style of the code's own, whose code no call is seen to run.

use super::compare_ecma::{compared, lines};

const SKILLS: &str = r#"
import dataclasses
import json
from anthropic import Anthropic

@dataclasses.dataclass
class Skill:
    name: str
    schema: dict
    handler: object
    async def execute(self, one, two):
        return await self.handler(one, two)

def with_log(work):
    async def inner(*args, **kwargs):
        log.info("run")
        return await work(*args, **kwargs)
    return inner

def shown(name):
    async def inner(args, context):
        return args["berth"]
    return inner

async def save(PARAMETERS):
    return db.save(READ)

def skills():
    return [
        Skill(name="save_berth", handler=CODE, schema={"name": "save_berth", "description": "b", "input_schema": {"type": "object", "properties": {"berth": {"type": "string"}, "note": {"type": "string"}}, "required": ["berth"]}}),
    ]
MORE
"#;

/// Tools that agree, faults, and what nobody can tell.
fn told(parameters: &str, read: &str, code: &str, more: &str) -> (usize, usize, usize) {
    let source = SKILLS
        .replace("PARAMETERS", parameters)
        .replace("READ", read);
    let source = source.replace("CODE", code).replace("MORE", more);
    let found = compared(&[("a.py", &source)]);
    let counts = (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
    );
    println!("{:?}", lines(&found));
    counts
}

#[test]
fn a_parameter_of_a_usual_name_gets_the_arguments() {
    for parameters in [
        "args: dict, context",
        "context, _args",
        "tool_input: dict[str, Any], context=None",
        "raw_args, context",
    ] {
        let name = ["tool_input", "raw_args", "_args"]
            .into_iter()
            .find(|name| parameters.contains(name))
            .unwrap_or("args");
        for code in ["save", "with_log(save)"] {
            let correct = told(
                parameters,
                &format!("{name}[\"berth\"], {name}.get(\"note\")"),
                code,
                "",
            );
            assert_eq!(correct, (1, 0, 0), "{parameters} {code}");
            let fault = told(parameters, &format!("{name}[\"place\"]"), code, "");
            assert_eq!(fault, (0, 1, 0), "{parameters} {code}");
        }
    }
    // Nothing says what these are.
    for parameters in ["one, two", "args: str", "args: list[str]", "*args"] {
        assert_eq!(
            told(parameters, "row[\"place\"]", "save", ""),
            (0, 0, 1),
            "{parameters}"
        );
    }
}

#[test]
fn a_function_that_makes_the_code_is_followed() {
    assert_eq!(told("args", "1", "shown(\"x\")", ""), (1, 0, 0));
    let (_, faults, _) = told("args", "1", "shown(\"x\")", "");
    assert_eq!(faults, 0);
}

/// Code that is put there later may give the arguments something more.
#[test]
fn code_that_is_replaced_later_may_get_more() {
    let more = "def ready(all):\n    for one in all:\n        one.handler = with_user(one.handler)\n    return all\n";
    assert_eq!(told("args", "args[\"place\"]", "save", more), (0, 0, 1));
    assert_eq!(told("args", "args[\"berth\"]", "save", more), (1, 0, 0));
}

/// What the calls hand in says whether it is what the model gave.
#[test]
fn a_call_that_hands_in_something_else_leaves_the_tool_open() {
    let calls = |given: &str| {
        format!("async def run(tool, given):\n    return await tool.handler({given})\n")
    };
    for given in ["given", "given or {}", "given.input", "json.loads(given)"] {
        assert_eq!(
            told("args", "args[\"place\"]", "save", &calls(given)),
            (0, 1, 0),
            "{given}"
        );
    }
    let own = "{\"place\": given.berth}";
    for given in ["reshaped(given)", "await approved(given)", own] {
        assert_eq!(
            told("args", "args[\"place\"]", "save", &calls(given)),
            (0, 0, 1),
            "{given}"
        );
    }
    // Beside a call that hands in what it got, one with an object of the code's own says nothing.
    let both = |given: &str| {
        let second = calls(given).replace("def run", "def rerun");
        format!("{}{second}", calls("given"))
    };
    let other = both("{\"status\": 1}");
    assert_eq!(told("args", "args[\"place\"]", "save", &other), (0, 1, 0));
    assert_eq!(told("args", "args[\"berth\"]", "save", &other), (1, 0, 0));
    // This one gives the very field the model does not know, so the code may read it for that call.
    assert_eq!(
        told("args", "args[\"place\"]", "save", &both(own)),
        (0, 0, 1)
    );
    let remade = both("reshaped(given)");
    assert_eq!(told("args", "args[\"place\"]", "save", &remade), (0, 0, 1));
}
