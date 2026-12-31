//! A class of the app that only holds values, made by a method of the class: `Told.ok(args)`.

use super::compare_ecma::{compared, lines};

fn told(code: &str) -> (usize, Vec<String>, usize) {
    let source = format!(
        r#"
import dataclasses, json
from openai import OpenAI
TOOLS = [{{"type": "function", "function": {{"name": "tides", "description": "t", "parameters": {{"type": "object", "properties": {{"port": {{"type": "string"}}}}, "required": ["port"]}}}}}}]
@dataclasses.dataclass
class Told:
    status: str
    data: object = None
    @classmethod
    def ok(cls, data=None):
        return cls(status="ok", data=data)
def turn(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message
    for call in message.tool_calls:
        args = json.loads(call.function.arguments)
        if call.function.name == "tides":
            {code}
            messages.append({{"role": "tool", "tool_call_id": call.id, "content": str(told.data)}})
"#
    );
    let found = compared(&[("app/turn.py", &source)]);
    (found.agree, lines(&found), found.not_compared.len())
}

#[test]
fn what_a_class_method_makes_is_followed() {
    let direct = told("told = Told(status=\"ok\", data=args)");
    assert_eq!(direct.2, 0);
    for code in ["told = Told.ok(args)", "told = Told.ok(data=dict(args))"] {
        assert_eq!(told(code), direct, "{code}");
    }
    assert_eq!(
        told("told = Told.ok(tides.of(args[\"port\"].strip()))"),
        (1, vec![], 0)
    );
    let wrong = told("told = Told.ok(tides.of(args[\"harbour\"].strip()))").1;
    assert!(
        wrong.len() == 1 && wrong[0].contains("harbour"),
        "{wrong:?}"
    );
}

#[test]
fn code_that_is_not_read_still_leaves_it_open() {
    let found = told("told = Told.ok(remote.run(args))");
    assert!(found.1.is_empty() && found.2 == 1, "{found:?}");
}
