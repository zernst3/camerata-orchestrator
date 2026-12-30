//! Arguments that one function checks for many tools, with the schema each gives it, and what such
//! a schema and the code after it may look like.

use super::compare_ecma::{compared, lines};

/// Tools that agree, faults, and what nobody can tell.
fn told(source: &str) -> (usize, usize, usize) {
    let found = compared(&[("a.ts", source)]);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

const SHARED: &str = r#"
import OpenAI from "openai";
import { z } from "zod";
const shipSchema = z.object({ harbour: z.string() });
const berthSchema = CHECK;
function checked<T>(schema: z.ZodType<T>, input: unknown): T {
  const result = schema.safeParse(input);
  if (!result.success) throw new Error(z.prettifyError(result.error));
  return result.data;
}
const text = (name: string) => ({ type: "object", properties: { [name]: { type: "string" } }, required: [name] });
const tools: any = [
  { type: "function", function: { name: "find_ship", description: "b", parameters: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } } },
  { type: "function", function: { name: "drop_berth", description: "b", parameters: { type: "object", properties: { berth: { type: "string" } }, required: ["berth"] } } },
];
export async function turn(messages: any, db: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const t of r.choices[0].message.tool_calls) {
    const input = JSON.parse(t.function.arguments);
    switch (t.function.name) {
      case "find_ship": messages.push(await db.find(checked(shipSchema, input).harbour)); break;
      case "drop_berth": {
        const given = checked(berthSchema, input);
        messages.push(await db.drop(USE));
        break;
      }
    }
  }
}
"#;

fn shared(check: &str, code: &str) -> (usize, usize, usize) {
    told(&SHARED.replace("CHECK", check).replace("USE", code))
}

#[test]
fn each_tool_has_the_schema_it_gives() {
    assert_eq!(
        shared("z.object({ berth: z.string() })", "given.berth"),
        (2, 0, 0)
    );
    assert_eq!(
        shared("z.object({ place: z.string() })", "given.place"),
        (1, 1, 0)
    );
    // One that the code does not show.
    let (agree, faults, open) = shared("load(\"berth\")", "given.berth");
    assert_eq!((agree, faults, open), (1, 0, 1));
}

/// The model gives an object, so what the schema says of a text or a list is not about it.
#[test]
fn a_schema_that_takes_a_text_or_a_list_as_well() {
    let or_more = |one: &str| format!("z.union([{one}, z.string(), z.array(z.string()).min(1)])");
    assert_eq!(
        shared(&or_more("z.object({ berth: z.string() })"), "given.berth"),
        (2, 0, 0)
    );
    assert_eq!(
        shared(&or_more("z.object({ place: z.string() })"), "given.place"),
        (1, 1, 0)
    );
    // It takes the described name beside another.
    let both = or_more("z.object({ berth: z.string() }), z.object({ place: z.string() })");
    assert_eq!(shared(&both, "given.berth ?? given.place").1, 0);
    // One that makes something else of a text may give the fields any name.
    let made =
        "z.union([z.object({ place: z.string() }), z.string().transform((x) => ({ place: x }))])";
    assert_eq!(shared(made, "given.place").1, 0);
}

#[test]
fn one_of_two_schemas() {
    let of = |one: &str, other: &str| {
        let source = SHARED.replace("CHECK", "z.object({ berth: z.string() })");
        let source = source.replace(
            "checked(berthSchema, input)",
            "(db.all ? ONE : OTHER).parse(input)",
        );
        let schema = |name: &str| format!("z.object({{ {name}: z.string() }})");
        told(
            &source
                .replace("ONE", &schema(one))
                .replace("OTHER", &schema(other))
                .replace("USE", &format!("given.{one}")),
        )
    };
    assert_eq!(of("berth", "berth"), (2, 0, 0));
    assert_eq!(of("place", "place"), (1, 1, 0));
    assert_eq!(of("berth", "place").1, 0);
}

/// `Array.isArray(given)` never holds for the arguments of a call.
#[test]
fn what_is_done_with_a_list_is_about_no_field() {
    let source = SHARED.replace(
        "CHECK",
        "z.union([z.object({ FIELD: z.string() }), z.array(z.string())])",
    );
    let source = source.replace("USE", "all(given)")
        + r#"
function all(given: any) {
  if (Array.isArray(given)) {
    if (given.length === 0) throw new Error("none");
    return given;
  }
  return given.FIELD.trim();
}
"#;
    assert_eq!(told(&source.replace("FIELD", "berth")), (2, 0, 0));
    assert_eq!(told(&source.replace("FIELD", "place")), (1, 1, 0));
    // Where it is no list, it is the arguments, and `place` is asked of them.
    let source = source.replace("(Array.isArray(given))", "(!Array.isArray(given))");
    let source = source.replace("return given;", "return given.place.trim();");
    let source = source.replace("if (given.length === 0) throw new Error(\"none\");", "");
    let found = compared(&[("a.ts", &source.replace("FIELD", "berth"))]);
    assert_eq!(found.differences.len(), 1);
    assert!(lines(&found).join("\n").contains("place"));
}

#[test]
fn a_copy_of_all_entries_has_the_same_fields() {
    let copy = |field: &str| {
        let source = SHARED
            .replace("CHECK", "z.object({})")
            .replace("checked(berthSchema, input)", "copied(input)");
        let source = source.replace("USE", &format!("given.{field}.trim()"));
        told(&(source + "\nfunction copied(value: any): any {\n  if (!value) throw new Error(\"none\");\n  return Object.fromEntries(Object.entries(value));\n}\n"))
    };
    assert_eq!(copy("berth"), (2, 0, 0));
    assert_eq!(copy("place"), (1, 1, 0));
}
