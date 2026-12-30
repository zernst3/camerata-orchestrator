//! A check that refuses the arguments is a fault only where the code gives up then.

use super::compare_ecma::{compared, lines};

/// `light` is described as a text, and the schema takes a yes or no. `body` is the code of the tool.
fn berth(body: &str) -> (Vec<String>, usize) {
    let source = r#"import Anthropic from "@anthropic-ai/sdk";
import { z } from "zod";
const Berth = z.object({ berth: z.string(), light: z.boolean() });
const tools = [
  { name: "book_berth", description: "b", input_schema: { type: "object", properties: { berth: { type: "string" }, light: { type: "string" } }, required: ["berth", "light"] } },
];
function run(name: string, input: any) {
  if (name === "book_berth") {
    BODY
  }
  return { error: "no such tool" };
}
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type === "tool_use") out.push({ type: "tool_result", tool_use_id: block.id, content: run(block.name, block.input) });
  }
}
"#;
    let found = compared(&[("a.ts", &source.replace("BODY", body))]);
    (lines(&found), found.not_compared.len())
}

#[test]
fn code_that_gives_up_after_the_check_has_the_fault() {
    for body in [
        "const given = Berth.parse(input); return book(given.berth, given.light);",
        "const r = Berth.safeParse(input); if (!r.success) return { error: r.error.message }; return book(r.data.berth, r.data.light);",
        "const r = Berth.safeParse(input); if (!r.success) { console.warn(input); throw new Error(`bad ${input.berth}`); } return book(r.data.berth, r.data.light);",
        "const { success, data, error } = Berth.safeParse(input); if (!success) return { error }; return book(data.berth, data.light);",
        "const r = Berth.safeParse(input); return r.success ? book(r.data.berth, r.data.light) : { error: r.error };",
        "const r = Berth.safeParse(input); if (r.success) { return book(r.data.berth, r.data.light); } return { error: r.error };",
        "try { const given = Berth.parse(input); return book(given.berth, given.light); } catch (e) { return { error: String(e) }; }",
        "let out; try { const given = Berth.parse(input); out = book(given.berth, given.light); } catch (e) { out = { error: e.message }; } return out;",
    ] {
        let (found, open) = berth(body);
        assert_eq!((found.len(), open), (1, 0), "{body}: {found:?}");
        assert!(found[0].contains("light is a text, checked as a yes or no"), "{found:?}");
    }
}

#[test]
fn code_that_goes_on_with_the_arguments_is_open() {
    for body in [
        "const r = Berth.safeParse(input); const a = r.success ? r.data : input; return book(a.berth, a.light);",
        "const r = Berth.safeParse(input); if (!r.success) console.warn(\"odd\"); return book(input.berth, input.light);",
        "try { const given = Berth.parse(input); return book(given.berth, given.light); } catch (e) { return book(input.berth, input.light === \"on\"); }",
        "let given = input; try { given = Berth.parse(input); } catch (e) { console.warn(e); } return book(given.berth, given.light);",
    ] {
        let (found, open) = berth(body);
        assert_eq!((found.len(), open), (0, 1), "{body}: {found:?}");
    }
}

#[test]
fn a_value_that_stands_in_for_a_refused_one_refuses_nothing() {
    let source = |light: &str| {
        let source = r#"import { generateText, tool } from "ai";
import { z } from "zod";
const Berth = z.object({ berth: z.string(), light: LIGHT });
const tools = [{ name: "book_berth", description: "b", input_schema: { type: "object", properties: { berth: { type: "string" }, light: { type: "string", enum: ["red", "green"] } }, required: ["berth"] } }];
export async function turn(client, messages) {
  const reply = await client.messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type === "tool_use" && block.name === "book_berth") {
      const given = Berth.parse(block.input);
      await book(given.berth, given.light);
    }
  }
}
"#;
        lines(&compared(&[("a.ts", &source.replace("LIGHT", light))]))
    };
    assert_eq!(source("z.boolean().catch(false)"), [""; 0]);
    assert_eq!(source(r#"z.enum(["red"]).catch("red")"#), [""; 0]);
    assert_eq!(source("z.boolean()").len(), 1);
}

#[test]
fn python_code_that_goes_on_is_open() {
    let berth = |body: &str| {
        let source = r#"import anthropic
from pydantic import BaseModel, ValidationError
class Berth(BaseModel):
    berth: str
    lights: list[str]
TOOLS = [{"name": "book_berth", "description": "b", "input_schema": {"type": "object", "properties": {"berth": {"type": "string"}, "lights": {"type": "string"}}, "required": ["berth", "lights"]}}]
def run(name, args):
    if name == "book_berth":
BODY
    return "no such tool"
def turn(messages):
    reply = anthropic.Anthropic().messages.create(model="m", max_tokens=9, messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use":
            messages.append(run(block.name, block.input))
"#;
        let body: String = body.lines().map(|l| format!("        {l}\n")).collect();
        let found = compared(&[("a.py", &source.replace("BODY\n", &body))]);
        (lines(&found).len(), found.not_compared.len())
    };
    for ends in [
        "given = Berth(**args)\nreturn book(given.berth, given.lights)",
        "try:\n    given = Berth(**args)\nexcept ValidationError as e:\n    return f\"bad {e}\"\nreturn book(given.berth, given.lights)",
        "try:\n    given = Berth(**args)\nexcept ValidationError as e:\n    logger.error(args)\n    raise\nreturn book(given.berth, given.lights)",
    ] {
        assert_eq!(berth(ends), (1, 0), "{ends}");
    }
    for goes_on in [
        "try:\n    given = Berth(**args)\nexcept ValidationError:\n    return book(args[\"berth\"], [args[\"lights\"]])\nreturn book(given.berth, given.lights)",
        "try:\n    Berth(**args)\nexcept ValidationError as e:\n    print(e)\nreturn book(args[\"berth\"], args[\"lights\"])",
    ] {
        assert_eq!(berth(goes_on), (0, 1), "{goes_on}");
    }
}
