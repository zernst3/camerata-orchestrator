//! The arguments go to a function of the app inside an object, `makeFrom({ given: input })`, or a
//! callback in the tool's own code reads them. Nothing of that may be passed over.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

/// Two tools of the same kind, each a class of its own, so what both call is shared.
fn app(input: &str, code: &str) -> Compared {
    let tool = |name: &str, class: &str| {
        format!(
            r#"
import {{ z }} from "zod";
import {{ DefineTool }} from "./define";
import {{ BaseTool }} from "./base";
import {{ runShared, makeFrom, makePlain }} from "./shared";
const schema = z.object({{ port: z.string(), days: z.number().optional(), name: z.string() }});
@DefineTool({{ name: "{name}", description: "t" }})
export class {class} extends BaseTool {{
  readonly inputSchema = schema;
  constructor(private readonly service: any) {{ super(); }}
  async execute({{ {input}, context: {{ workspace }} }}: ToolArgs) {{ {code} }}
}}
"#
        )
    };
    let shared = r#"
import { trimAll, remade } from "outside/utils";
export async function runShared({ port, run }) { const found = await lookup(port); return run({ found }); }
export function makeFrom({ given, app }) { const { port, name } = trimAll(given, ["port", "name"]); return { port, name, days: given.days ?? 1, app }; }
export function makePlain({ given, app }) { const made = remade(given); return { made, days: given.days ?? 1, app }; }
"#;
    let turn = r#"
import { Tides } from "./tides";
import { Reefs } from "./reefs";
import { generateText } from "ai";
const tools = [new Tides(service), new Reefs(service)];
export async function turn(messages) {
  const set = {};
  for (const one of tools) { set[one.name] = { description: "x", inputSchema: one.inputSchema, execute: async (input) => one.execute({ input, context: { workspace: "w" } }) }; }
  return generateText({ model: "m", messages, tools: set });
}
"#;
    compared(&[
        ("src/base.ts", "export abstract class BaseTool { abstract readonly inputSchema; abstract execute(args: ToolArgs): Promise<any>; }"),
        ("src/define.ts", r#"export const DefineTool = (definition) => (target) => { Reflect.defineMetadata("tool", definition, target); };"#),
        ("src/shared.ts", shared),
        ("src/tides.ts", &tool("tides", "Tides")),
        ("src/reefs.ts", &tool("reefs", "Reefs")),
        ("src/turn.ts", turn),
    ])
}

fn said_never(found: &Compared) -> usize {
    let never = found.unread.iter();
    never.filter(|one| one.reason.contains("never")).count()
}

#[test]
fn a_callback_in_the_code_of_a_tool_is_its_own() {
    let find = |name: &str| {
        format!("return runShared({{ port: input.port, run: async ({{ found }}) => this.service.find({{ found, days: input.days, name: input.{name} }}) }});")
    };
    let found = app("input", &find("name"));
    assert_eq!(
        (found.agree, lines(&found), said_never(&found)),
        (2, vec![], 0)
    );
    let found = app("input", &find("title"));
    assert_eq!(found.agree, 0);
    assert!(lines(&found).iter().any(|line| line.contains("title")));
}

#[test]
fn names_beside_the_arguments_are_read() {
    let found = app("input", "return makeFrom({ given: input, app: 1 });");
    assert_eq!(
        (found.agree, lines(&found), said_never(&found)),
        (2, vec![], 0)
    );
}

#[test]
fn names_that_are_left_out_are_not_read() {
    for way in ["omit", "removeKeys"] {
        let code = format!("return makeFrom({{ rest: {way}(input, [\"port\", \"name\"]), days: input.days ?? 1 }});");
        let found = app("input", &code);
        assert_eq!(
            (lines(&found), found.not_compared.len()),
            (vec![], 2),
            "{way}"
        );
    }
}

/// Many tools and other code use one helper, so what it gives back comes from what this call hands
/// in: a row of the database is not the arguments of the tool that saves one.
#[test]
fn a_row_that_goes_through_the_same_helper_is_no_argument() {
    for helper in [
        "export const shown = ({ row, app }) => row;",
        "export const shown = ({ row }) => { const { createdAt, ...rest } = row; return { ...rest, createdAt: day(createdAt) }; };",
        "const full = ({ row }) => ({ ...row, ...row.changed });\nexport const shown = ({ row }) => full({ row });",
    ] {
        let source = format!(
            r#"
import OpenAI from "openai";
{helper}
const tools: OpenAI.ChatCompletionTool[] = [
  {{ type: "function", function: {{ name: "save", description: "s", parameters: {{ type: "object", properties: {{ title: {{ type: "string" }} }}, required: ["title"] }} }} }},
  {{ type: "function", function: {{ name: "show", description: "s", parameters: {{ type: "object", properties: {{ id: {{ type: "string" }} }}, required: ["id"] }} }} }},
];
export async function run(call: OpenAI.ChatCompletionMessageToolCall) {{
  const args = JSON.parse(call.function.arguments);
  switch (call.function.name) {{
    case "save": {{ const made = shown({{ row: args }}); return db.save(made.title.trim()); }}
    case "show": {{ const row = shown({{ row: await db.find(args.id) }}); return row.title.trim() + row.owner.trim(); }}
  }}
}}
"#
        );
        let found = compared(&[("a.ts", &source)]);
        assert_eq!((found.agree, lines(&found), found.not_compared.len()), (2, vec![], 0), "{helper}");
        // The fault beside it is still one.
        let found = compared(&[("a.ts", &source.replace("made.title", "made.heading"))]);
        assert!(lines(&found).iter().any(|line| line.contains("heading")), "{helper}: {:?}", lines(&found));
    }
}

#[test]
fn what_goes_out_of_sight_is_said() {
    for (input, code) in [
        ("input", "return makePlain({ given: input, app: 1 });"),
        ("input: { port, ...input }", "return this.service.make({ days: input.days ?? 1, all: { ...input, port: port.trim() } });"),
        ("input: { port, ...input }", "return this.service.make({ input });"),
    ] {
        let found = app(input, code);
        assert_eq!((lines(&found), said_never(&found)), (vec![], 0), "{code}");
        assert_eq!(found.not_compared.len(), 2, "{code}");
    }
}
