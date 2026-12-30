//! What a server checks the arguments with says more than their names: a value the description
//! allows can still be refused.

use super::compare_ecma::{compared, lines};

/// `check` is what the schema says about `light`, `given` what is checked.
fn server(told: &str, check: &str, given: &str) -> Vec<String> {
    let source = r#"import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { CallToolRequestSchema, ListToolsRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import { z } from "zod";
const server = new Server({ name: "harbour", version: "1.0.0" }, { capabilities: { tools: {} } });
const Berth = z.object({ berth: z.string(), CHECK });
server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: [
  { name: "book_berth", description: "b", inputSchema: { type: "object", properties: { berth: { type: "string" }, light: TOLD }, required: ["berth", "light"] } },
] }));
server.setRequestHandler(CallToolRequestSchema, async (request) => {
  const { name, arguments: args } = request.params;
  switch (name) {
    case "book_berth": {
      const given = Berth.parse(GIVEN);
      return { content: [{ type: "text", text: await book(given.berth, given.light) }] };
    }
    default: throw new Error("no such tool");
  }
});
"#;
    let source = source
        .replace("TOLD", told)
        .replace("CHECK", check)
        .replace("GIVEN", given);
    let found = compared(&[("s.ts", &source)]);
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
    lines(&found)
}

const TEXT: &str = r#"{ type: "string" }"#;
const ONE_OF: &str = r#"{ type: "string", enum: ["red", "green"] }"#;

#[test]
fn a_check_that_refuses_what_the_model_is_told_is_a_fault() {
    assert_eq!(
        server(TEXT, "light: z.boolean()", "args"),
        ["book_berth light is a text, checked as a yes or no s.ts:7 s.ts:13"]
    );
    assert_eq!(
        server(ONE_OF, r#"light: z.enum(["red", "blue"])"#, "args"),
        ["book_berth light may be green, which is refused s.ts:7 s.ts:13"]
    );
}

#[test]
fn a_check_that_takes_it_is_none() {
    for check in [
        "light: z.string()",
        "light: z.string().min(1).optional()",
        "light: z.coerce.boolean()",
        "light: z.preprocess((v) => v === \"on\", z.boolean())",
        "light: z.union([z.string(), z.boolean()])",
        "light: z.any()",
        "light: flag",
    ] {
        assert_eq!(server(TEXT, check, "args"), [""; 0], "{check}");
    }
    let more = r#"light: z.enum(["red", "green", "blue"])"#;
    assert_eq!(server(ONE_OF, more, "args"), [""; 0]);
}

#[test]
fn what_the_code_sets_before_the_check_is_not_from_the_model() {
    let made = r#"{ ...args, light: args.light === "on" }"#;
    assert_eq!(server(TEXT, "light: z.boolean()", made), [""; 0]);
    // The description does not have `user`, and need not.
    let check = "light: z.string(), user: z.string()";
    let set = "{ ...args, user: session.user }";
    assert_eq!(server(TEXT, check, set), [""; 0]);
    assert_eq!(
        server(TEXT, check, "args"),
        ["book_berth needs user [-] s.ts:7 s.ts:13"]
    );
}

#[test]
fn a_field_the_model_may_leave_out_is_refused_when_the_check_wants_it() {
    let source = |needed: &str| {
        let tools = format!(
            r#"import anthropic
from pydantic import BaseModel, field_validator
class Berth(BaseModel):
    berth: str
    lights: list[str]
TOOLS = [{{"name": "book_berth", "description": "b", "input_schema": {{"type": "object", "properties": {{"berth": {{"type": "string"}}, "lights": LIGHTS}}, "required": [{needed}]}}}}]
def turn(messages):
    reply = anthropic.Anthropic().messages.create(model="m", max_tokens=9, messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use" and block.name == "book_berth":
            given = Berth(**block.input)
            book(given.berth, given.lights)
"#
        );
        tools
    };
    let list = r#"{"type": "array", "items": {"type": "string"}}"#;
    let text = r#"{"type": "string"}"#;
    let said = |source: String| lines(&compared(&[("a.py", &source)]));
    let both = r#""berth", "lights""#;
    assert_eq!(said(source(both).replace("LIGHTS", list)), [""; 0]);
    assert_eq!(
        said(source(r#""berth""#).replace("LIGHTS", list)),
        ["book_berth may lack lights a.py:6 a.py:11"]
    );
    let refused = source(both).replace("LIGHTS", text);
    assert_eq!(
        said(refused.clone()),
        ["book_berth lights is a text, checked as a list a.py:6 a.py:11"]
    );
    // The class makes a list of it first.
    let made = refused.replace(
        "    lights: list[str]\n",
        "    lights: list[str]\n    @field_validator(\"lights\", mode=\"before\")\n    @classmethod\n    def split(cls, v):\n        return v.split(\",\")\n",
    );
    assert_eq!(said(made), [""; 0]);
    // It reads a number from a text by itself.
    let number = refused.replace("lights: list[str]", "lights: int");
    assert_eq!(said(number), [""; 0]);
}
