//! A tool that is told in one place and made in another, code given as an argument that gets the
//! arguments of a call, and schemas that a function of the repository turns into another form.

use super::compare_ecma::{compared, lines};

/// Tools that agree, faults, and what nobody can tell.
fn told(source: &str) -> (usize, usize, usize) {
    let found = compared(&[("a.ts", source)]);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

const TOLD_AND_MADE: &str = r#"import { tool } from "@langchain/core/tools";
import OpenAI from "openai";
import { z } from "zod";
export const SAVE = "save_berth";
export function definitions(all: boolean): any[] {
  return [{ type: "function", function: { name: SAVE, description: "b", parameters: { type: "object", properties: { TOLD: { type: "string" }, note: { type: "string" } }, required: ["TOLD", "note"] } } }];
}
export const createSave = ({ store }: any) => tool(
  async ({ berth, note }) => { await store.save(berth.trim(), note.trim()); return "ok"; },
  { name: SAVE, description: "Save", schema: z.object({ berth: z.string(), note: z.string() }) },
);
export async function turn(messages: any, run: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools: definitions(true) });
  for (const c of r.choices[0].message.tool_calls) messages.push(await run.pass(c.function.name, c.function.arguments));
}
"#;

#[test]
fn the_tool_with_the_same_constant_for_a_name_runs_it() {
    assert_eq!(told(&TOLD_AND_MADE.replace("TOLD", "berth")), (2, 0, 0));
    let found = compared(&[("a.ts", &TOLD_AND_MADE.replace("TOLD", "place"))]);
    let said = lines(&found).join("\n");
    assert_eq!((found.agree, found.differences.len()), (1, 1), "{said}");
    assert!(said.contains("save_berth needs berth [place]"), "{said}");
}

/// Two tools may have one name by chance.
#[test]
fn the_same_text_written_twice_is_open() {
    let source = TOLD_AND_MADE.replace("TOLD", "place");
    let source = source.replace(
        "{ name: SAVE, description: \"Save\"",
        "{ name: \"save_berth\", description: \"Save\"",
    );
    let (_, faults, open) = told(&source);
    assert_eq!((faults, open), (0, 1));
}

/// Nobody can say which of the two runs.
#[test]
fn two_tools_made_with_the_constant_are_open() {
    let source = TOLD_AND_MADE.replace("TOLD", "place");
    let made = &source
        [source.find("export const createSave").unwrap()..source.find("export async").unwrap()];
    let source = format!("{source}\n{}", made.replace("createSave", "createOther"));
    let (_, faults, open) = told(&source);
    assert_eq!((faults, open), (0, 1));
}

/// A package may hand on what `langchain` has. A file of the repository is read itself.
#[test]
fn langchain_by_way_of_another_package() {
    let of = |from: &str| {
        told(
            &TOLD_AND_MADE
                .replace("TOLD", "place")
                .replace("@langchain/core/tools", from),
        )
    };
    assert_eq!(of("@acme/agents/langchain/tools"), (1, 1, 0));
    assert_eq!(of("@acme/agents/other/tools").1, 0);
    assert_eq!(of("./langchain/tools").1, 0);
}

const GIVEN: &str = r#"import { tool } from "@langchain/core/tools";
import { z } from "zod";
const schema = z.object({ berth: z.string(), note: z.string() });
const SAVE = "save_berth";
function saveTool(execute: (input: any, call: string) => Promise<string>) {
  return tool((input, runtime) => { const call = runtime.id; return execute(input, call); },
    { name: SAVE, schema, description: "Save" });
}
export function make(store: any) {
  return { tool: saveTool(async (input, call) => { await store.save(input.READ.trim(), input.note.trim()); return call; }) };
}
"#;

#[test]
fn code_given_as_an_argument_gets_the_arguments() {
    assert_eq!(told(&GIVEN.replace("READ", "berth")), (1, 0, 0));
    assert_eq!(told(&GIVEN.replace("READ", "place")), (0, 1, 0));
    // One that is not given the arguments reads something else.
    let source = GIVEN.replace("execute(input, call)", "execute(load(call), call)");
    assert_eq!(told(&source.replace("READ", "place")).1, 0);
}

const PY_GIVEN: &str = r#"
from agents import function_tool, Agent, FunctionTool
import json

def save_tool(execute):
    async def run(ctx, raw):
        args = json.loads(raw)
        return execute(args, ctx)
    return FunctionTool(name="save_berth", description="b", params_json_schema={"type": "object", "properties": {"berth": {"type": "string"}, "note": {"type": "string"}}, "required": ["berth", "note"]}, on_invoke_tool=run)

def make(store):
    return Agent(name="a", tools=[save_tool(lambda given, ctx: store.save(given["READ"].strip(), given["note"].strip()))])
"#;

#[test]
fn a_lambda_given_as_an_argument_gets_the_arguments() {
    let of = |field: &str| {
        let source = PY_GIVEN.replace("READ", field);
        let found = compared(&[("a.py", &source)]);
        (
            found.agree,
            found.differences.len(),
            found.not_compared.len(),
        )
    };
    assert_eq!(of("berth"), (1, 0, 0));
    assert_eq!(of("place"), (0, 1, 0));
}

const CONVERTED: &str = r#"import { tool } from "@langchain/core/tools";
import { z } from "zod";
import { zodToJsonSchema } from "zod-to-json-schema";
import OpenAI from "openai";
type Deps = { read: import('./x').All['state'];
  put: (o: { kind:
      | typeof ONE
      | typeof TWO; }) => void; };
const schema = z.object({ berth: z.string(), note: z.string() });
function toParameters(given: any) {
  if (given == null) return given;
  if ("_zod" in given) return z.toJSONSchema(given as z.core.$ZodType, { target: "draft-7" });
  if ("_def" in given) return zodToJsonSchema(given);
  return given;
}
export async function turn(messages: any, store: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools: [{ type: "function", function: { name: "save_berth", description: "b", parameters: toParameters(schema) } }] });
  for (const c of r.choices[0].message.tool_calls) {
    const args = JSON.parse(c.function.arguments);
    if (c.function.name === "save_berth") messages.push(await store.save(args.READ.trim(), args.note.trim()));
  }
}
"#;

/// The types in it are ones the grammar does not know.
#[test]
fn a_function_that_turns_a_schema_into_json() {
    assert_eq!(told(&CONVERTED.replace("READ", "berth")), (1, 0, 0));
    assert_eq!(told(&CONVERTED.replace("READ", "place")), (0, 1, 0));
    // One that gives back something else as well may have any field.
    let source = CONVERTED.replace(
        "if (given == null) return given;",
        "if (given == null) return load();",
    );
    let (_, faults, open) = told(&source.replace("READ", "place"));
    assert_eq!((faults, open), (0, 1));
}

/// `args as Shapes.core.Row` reads no field `Row`.
#[test]
fn the_type_of_a_cast_is_no_field() {
    let source = CONVERTED.replace(
        "store.save(args.READ.trim()",
        "store.save((args as Shapes.core.Row).READ.trim()",
    );
    assert_eq!(told(&source.replace("READ", "berth")), (1, 0, 0));
    let source = source.replace(
        "await store",
        "await show(args as Shapes.core.Row), await store",
    );
    let found = compared(&[("a.ts", &source.replace("READ", "berth"))]);
    assert!(!lines(&found).join("\n").contains("Row"));
}
