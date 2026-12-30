//! What code changes after it was made is not what it was: a table, the arguments an object of the
//! app keeps, a function an object holds.

use super::compare_ecma::{compared, lines};

type Files = Vec<(&'static str, String)>;

fn counted(files: &Files) -> (Vec<String>, usize, usize) {
    let given: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let found = compared(&given);
    (lines(&found), found.not_compared.len(), found.agree)
}

/// Two tools in a list. `drop_berth` is described with `ident`, and its code reads `id`.
const TOOLS: &str = r#"
export const add = { name: "add_berth", spec: { name: "add_berth", description: "b", input_schema: { type: "object", properties: { title: { type: "string" } }, required: ["title"] } }, run: (input) => save(input.title.trim()) };
export const drop = { name: "drop_berth", spec: { name: "drop_berth", description: "b", input_schema: { type: "object", properties: { ident: { type: "string" } }, required: ["ident"] } }, run: (input) => remove(input.id.trim()) };
export const LIST = [add, drop];
"#;

fn table(made: &str, change: &str, elsewhere: &str) -> Files {
    let turn = r#"import Anthropic from "@anthropic-ai/sdk";
import { BY_NAME } from "./table";
import { LIST } from "./tools";
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools: LIST.map((tool) => tool.spec), messages });
  for (const block of reply.content) {
    if (block.type !== "tool_use") continue;
    const tool = LOOKUP;
    if (tool) out.push(await tool.run(block.input));
  }
}
"#;
    let lookup = match made.contains("new Map") {
        true => "BY_NAME.get(block.name)",
        false => "BY_NAME[block.name]",
    };
    vec![
        ("tools.ts", TOOLS.to_string()),
        (
            "table.ts",
            format!("import {{ LIST }} from \"./tools\";\nimport {{ other }} from \"./other\";\n{change}\nexport const BY_NAME = {made};\n"),
        ),
        ("turn.ts", turn.replace("LOOKUP", lookup)),
        ("other.ts", format!("import {{ BY_NAME }} from \"./table\";\nimport {{ LIST }} from \"./tools\";\nexport const other = {{ run: (input) => remove(input.ident) }};\n{elsewhere}\n")),
    ]
}

const MAP: &str = "new Map(LIST.map((tool) => [tool.name, tool]))";
const ENTRIES: &str = "Object.fromEntries(LIST.map((tool) => [tool.name, tool]))";

#[test]
fn a_table_that_stays_as_it_is_shows_the_fault() {
    for made in [MAP, ENTRIES] {
        let (found, open, agree) = counted(&table(made, "", ""));
        assert_eq!((found.len(), open, agree), (1, 0, 1), "{made}: {found:?}");
        assert!(found[0].starts_with("drop_berth needs id [ident]"));
    }
}

#[test]
fn a_table_that_is_changed_shows_nothing_for_certain() {
    for (made, change, elsewhere) in [
        (MAP, "", "BY_NAME.set(\"drop_berth\", other);"),
        (ENTRIES, "", "BY_NAME.drop_berth = other;"),
        (ENTRIES, "", "BY_NAME[\"drop_berth\"] = other;"),
        (
            ENTRIES,
            "",
            "Object.assign(BY_NAME, { drop_berth: other });",
        ),
        (ENTRIES, "LIST[1] = { ...LIST[1], ...other };", ""),
        (MAP, "", "LIST.splice(1, 1, other);"),
    ] {
        let (found, open, _) = counted(&table(made, change, elsewhere));
        assert_eq!(found, [""; 0], "{change}{elsewhere}");
        assert!(open > 0, "{change}{elsewhere}");
    }
}

#[test]
fn the_arguments_an_object_keeps_may_change_there() {
    let app = |change: &str| {
        let turn = r#"import Anthropic from "@anthropic-ai/sdk";
import { run } from "./run";
const tools = [{ name: "drop_berth", description: "b", input_schema: { type: "object", properties: { ident: { type: "string" } }, required: ["ident"] } }];
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type === "tool_use") out.push(await run({ id: block.id, tool: block.name, params: block.input }));
  }
}
"#;
        let run = format!("export async function run(call) {{\n  {change}\n  if (call.tool === \"drop_berth\") return remove(call.params.id.trim());\n}}\n");
        counted(&vec![("turn.ts", turn.to_string()), ("run.ts", run)])
    };
    assert_eq!(app("").0.len(), 1);
    for change in [
        "call.params.id = call.params.ident;",
        "call.params = { ...call.params, id: call.params.ident };",
        "Object.assign(call.params, { id: call.params.ident });",
        "call.params = renamed(call.params);",
    ] {
        assert_eq!(app(change).0, [""; 0], "{change}");
    }
}

#[test]
fn a_function_an_object_holds_may_be_replaced() {
    let app = |change: &str| {
        let agent = r#"import Anthropic from "@anthropic-ai/sdk";
const tools = [{ name: "drop_berth", description: "b", input_schema: { type: "object", properties: { ident: { type: "string" } }, required: ["ident"] } }];
export class Agent {
  constructor(runTool) { this.runTool = runTool; }
  async turn(messages) {
    const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
    for (const block of reply.content) {
      if (block.type === "tool_use") out.push(await this.runTool(block.name, block.input));
    }
  }
}
"#;
        let main = format!("import {{ Agent }} from \"./agent\";\nasync function runTool(name, args) {{\n  if (name === \"drop_berth\") return remove(args.id.trim());\n}}\nconst agent = new Agent(runTool);\n{change}\nawait agent.turn([]);\n");
        counted(&vec![("agent.ts", agent.to_string()), ("main.ts", main)])
    };
    assert_eq!(app("").0.len(), 1);
    let (found, open, _) =
        app("agent.runTool = (name, args) => runTool(name, { ...args, id: args.ident });");
    assert_eq!((found.len(), open), (0, 1), "{found:?}");
}

#[test]
fn the_same_in_python() {
    let app = |in_run: &str, in_main: &str| {
        let agent = r#"import anthropic
from dataclasses import dataclass
TOOLS = [{"name": "drop_berth", "description": "b", "input_schema": {"type": "object", "properties": {"ident": {"type": "string"}}, "required": ["ident"]}}]
@dataclass
class Call:
    tool: str
    params: dict
class Agent:
    def __init__(self, run_tool):
        self.run_tool = run_tool
    def turn(self, messages):
        reply = anthropic.Anthropic().messages.create(model="m", max_tokens=9, messages=messages, tools=TOOLS)
        for block in reply.content:
            if block.type == "tool_use":
                messages.append(self.run_tool(Call(tool=block.name, params=block.input)))
"#;
        let main = format!("from agent import Agent\ndef run_tool(call):\n    {in_run}\n    if call.tool == \"drop_berth\":\n        return remove(call.params[\"id\"].strip())\nagent = Agent(run_tool)\n{in_main}\nagent.turn([])\n");
        counted(&vec![("agent.py", agent.to_string()), ("main.py", main)])
    };
    assert_eq!(app("pass", "").0.len(), 1);
    for (in_run, in_main) in [
        ("call.params[\"id\"] = call.params[\"ident\"]", ""),
        ("call.params.update(id=call.params[\"ident\"])", ""),
        (
            "call.params = {**call.params, \"id\": call.params[\"ident\"]}",
            "",
        ),
        (
            "pass",
            "agent.run_tool = lambda call: run_tool(renamed(call))",
        ),
        (
            "pass",
            "setattr(agent, \"run_tool\", lambda call: run_tool(renamed(call)))",
        ),
    ] {
        assert_eq!(app(in_run, in_main).0, [""; 0], "{in_run}{in_main}");
    }
}
