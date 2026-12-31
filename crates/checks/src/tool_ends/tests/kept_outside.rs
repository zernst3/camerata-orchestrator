//! The code of a tool puts its arguments into a variable outside of it: `result = args`. What is
//! done with it there decides whether anybody reads a field.

use super::compare_ecma::compared;

/// How many tools agree and stay open, and how many notes say that a field is never read.
fn told(file: &str, source: &str) -> (usize, usize, usize) {
    let found = compared(&[(file, source)]);
    assert_eq!(found.differences.len(), 0);
    let never = found.unread.iter();
    let never = never.filter(|one| one.reason.contains("never reads"));
    (found.agree, found.not_compared.len(), never.count())
}

fn ts(after: &str) -> (usize, usize, usize) {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
export async function brief(messages) {{
  let result = null;
  const agent = createAgent({{ model: "m", tools: {{ finish: tool({{ description: "d", inputSchema: z.object({{ guests: z.array(z.string()), notes: z.array(z.string()) }}), execute: async (briefing) => {{
    logger.info("Done", {{ count: briefing.guests.length }});
    result = briefing;
    return {{ success: true }};
  }} }}) }} }});
  await agent.generate({{ messages }});
  {after}
}}
"#
    );
    told("a.ts", &source)
}

fn py(after: &str) -> (usize, usize, usize) {
    let source = format!(
        r#"
import json
from openai import OpenAI
TOOLS = [{{"type": "function", "function": {{"name": "finish", "description": "d", "parameters": {{"type": "object", "properties": {{"guests": {{"type": "string"}}, "notes": {{"type": "string"}}}}, "required": ["guests", "notes"]}}}}}}]
def brief(messages):
    result = None
    def run(call):
        nonlocal result
        if call.function.name == "finish":
            args = json.loads(call.function.arguments)
            print(args["guests"])
            result = args
            return "ok"
    for call in client.chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message.tool_calls:
        run(call)
    {after}
"#
    );
    told("a.py", &source)
}

#[test]
fn a_field_that_is_read_outside_is_read() {
    assert_eq!(ts("return result?.notes;"), (1, 0, 0));
    assert_eq!(
        ts("if (!result) { return []; } return result.notes.join();"),
        (1, 0, 0)
    );
    assert_eq!(py("return result[\"notes\"]"), (1, 0, 0));
    assert_eq!(py("return result.get(\"notes\")"), (1, 0, 0));
}

#[test]
fn what_goes_on_as_a_whole_is_open() {
    for after in [
        "return result;",
        "if (!result) { return null; } return result;",
        "send(result);",
        "return { made: result };",
    ] {
        assert_eq!(ts(after), (0, 1, 0), "{after}");
    }
    assert_eq!(py("return result"), (0, 1, 0));
}

#[test]
fn a_field_that_nobody_reads_is_still_said() {
    assert_eq!(ts("return;"), (0, 0, 1));
    assert_eq!(ts("if (!result) { throw new Error(\"none\"); }"), (0, 0, 1));
    assert_eq!(py("return"), (0, 0, 1));
}

/// The type of the variable is made of the schema of the tool, so no code outside can ask for a
/// field that is not described.
#[test]
fn a_variable_of_the_type_of_the_schema_is_settled() {
    let told = |kind: &str, set: &str| {
        let source = format!(
            r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
const schema = z.object({{ guests: z.array(z.string()), notes: z.array(z.string()) }});
type Brief = z.infer<typeof schema>;
type Zoned = z.infer<typeof schema> & {{ zone?: string | null }};
type Other = {{ guests: string[]; [key: string]: unknown }};
export async function brief(messages) {{
  let result: {kind} = null;
  await agent.generate({{ messages, tools: {{ finish: tool({{ description: "d", inputSchema: schema, execute: async (briefing) => {{
    logger.info("Done", {{ count: briefing.guests.length }});
    result = {set};
    return {{ success: true }};
  }} }}) }} }});
  return result;
}}
"#
        );
        told("a.ts", &source)
    };
    assert_eq!(told("Brief | null", "briefing"), (1, 0, 0));
    assert_eq!(
        told("Zoned | null | undefined", "{ ...briefing, zone }"),
        (1, 0, 0)
    );
    // What this type leaves open is open.
    assert_eq!(told("Other | null", "briefing"), (0, 1, 0));
    assert_eq!(told("Brief | string | null", "briefing"), (0, 1, 0));
    assert_eq!(told("unknown", "briefing"), (0, 1, 0));
}
