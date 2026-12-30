//! What a description says about the value of a field, against what the code does with it. Every
//! fault has a correct twin that looks like it.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

/// A tool of the package `ai` with these fields and this code. The code gets `args`.
fn tool(fields: &str, code: &str) -> Compared {
    let source = format!(
        r#"
import {{ generateText, tool }} from "ai";
import {{ z }} from "zod";
const search = tool({{ description: "s", inputSchema: z.object({{ {fields} }}), execute: async (args) => {{ {code} }} }});
export const answer = (prompt) => generateText({{ prompt, tools: {{ search }} }});
"#
    );
    compared(&[("src/a.ts", &source)])
}

fn is_quiet(fields: &str, code: &str) {
    let found = tool(fields, code);
    assert_eq!(found.lines(), [""; 0], "{fields}\n{code}");
    assert_eq!(found.agree, 1, "{fields}\n{code}");
}

fn is_fault(fields: &str, code: &str, part: &str) {
    let found = tool(fields, code);
    let said = lines(&found);
    assert_eq!(said.len(), 1, "{fields}\n{code}\n{:#?}", found.lines());
    assert!(said[0].contains(part), "{part}: {said:?}");
    assert_eq!((found.agree, found.not_compared.len()), (0, 0), "{code}");
}

#[test]
fn a_field_that_may_be_left_out_and_is_used_as_if_it_were_there() {
    let uses = [
        "return find(args.text.trim());",
        "const { text } = args; return find(text.trim());",
        "const text = args.text; return find(text[0]);",
        "return find((args.text as string).trim());",
        "return deep ? findAll(args.text.trim()) : find(args.text.trim());",
        "const row = await load(); if (!row) return null; return find(args.text.trim());",
        "if (process.env.DEEP) return find(args.text.trim()); return null;",
    ];
    for code in uses {
        for may in ["optional()", "nullish()", "nullable()", "min(2).optional()"] {
            is_fault(&format!("text: z.string().{may}"), code, "may lack text");
        }
        for must in [
            "z.string()",
            "z.string().default(\"\")",
            "z.string().optional().default(\"\")",
            "z.string().min(2)",
        ] {
            is_quiet(&format!("text: {must}"), code);
        }
    }
    let may = "text: z.string().optional()";
    for code in [
        "return find(args.text?.trim());",
        "return find((args.text ?? \"\").trim());",
        "if (!args.text) return null; return find(args.text.trim());",
        "return args.text ? find(args.text.trim()) : null;",
        "return args.text && find(args.text.trim());",
        "const { text = \"\" } = args; return find(text.trim());",
        "return find(args.text);",
    ] {
        is_quiet(may, code);
    }
}

#[test]
fn a_field_that_another_one_may_vouch_for_is_only_noted() {
    let fields = "kind: z.enum([\"text\", \"all\"]), text: z.string().optional()";
    for code in [
        "if (args.kind === \"text\") return find(args.text.trim()); return all();",
        "if (args.kind !== \"text\") return all(); return find(args.text.trim());",
        "const byText = args.kind === \"text\"; return byText ? find(args.text.trim()) : all();",
        "switch (args.kind) { case \"text\": return find(args.text.trim()); default: return all(); }",
        "const wrong = check(args); if (wrong) return wrong; if (args.kind === \"all\") return all(); return find(args.text.trim());\nfunction check(all) { return all.kind; }",
    ] {
        let found = tool(fields, code);
        assert_eq!(lines(&found), [""; 0], "{code}");
        assert_eq!(found.lines(), [""; 0], "{code}");
        let notes: Vec<_> = found.notes.iter().map(|note| &note.reason).collect();
        assert!(notes.len() == 1 && notes[0].contains("may leave out"), "{notes:?}");
    }
}

/// A schema may ask for a field by a check of the whole.
#[test]
fn a_check_of_the_whole_may_ask_for_the_field() {
    let source = |check: &str| {
        format!(
            r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
const schema = z.object({{ text: z.string().optional(), id: z.string().optional() }}){check};
export const search = tool({{ description: "s", inputSchema: schema, execute: async (args) => find(args.text.trim(), args.id) }});
"#
        )
    };
    let quiet = compared(&[("src/a.ts", &source(".refine((all) => all.text || all.id)"))]);
    assert_eq!(quiet.lines(), [""; 0]);
    let fault = compared(&[("src/a.ts", &source(".strict()"))]);
    assert_eq!(lines(&fault).len(), 1);
}

#[test]
fn a_method_that_the_kind_of_value_does_not_have() {
    for (kind, right, wrong) in [
        ("z.string()", "trim()", "map(find)"),
        ("z.string()", "slice(1)", "toFixed(2)"),
        ("z.enum([\"a\", \"b\"])", "toUpperCase()", "filter(Boolean)"),
        ("z.number().int()", "toFixed(2)", "trim()"),
        ("z.coerce.number()", "toFixed(2)", "split(\",\")"),
        ("z.array(z.string())", "map(find)", "split(\",\")"),
        ("z.array(z.string())", "includes(\"a\")", "toLowerCase()"),
        ("z.record(z.string(), z.number())", "size", "map(find)"),
        ("z.object({ a: z.string() })", "a", "forEach(find)"),
        ("z.boolean()", "toString()", "trim()"),
    ] {
        is_quiet(&format!("it: {kind}"), &format!("return args.it.{right};"));
        let wrong = format!("return args.it.{wrong};");
        is_fault(&format!("it: {kind}"), &wrong, "it is a");
        // The code asks what it is, or something else comes out of the schema.
        is_quiet(
            &format!("it: {kind}"),
            &format!("if (typeof args.it === \"string\") {wrong}"),
        );
        is_quiet(&format!("it: {kind}.transform(change)"), &wrong);
    }
    is_quiet(
        "it: z.union([z.string(), z.array(z.string())])",
        "return args.it.map(find);",
    );
}

#[test]
fn a_text_that_the_model_may_never_give() {
    let order = "order: z.enum([\"asc\", \"desc\"])";
    for code in [
        "return args.order === \"NAME\" ? up() : down();",
        "const { order } = args; if (order !== \"NAME\") return down(); return up();",
        "switch (args.order) { case \"NAME\": return up(); default: return down(); }",
        "return [\"NAME\"].includes(args.order) ? up() : down();",
    ] {
        is_quiet(order, &code.replace("NAME", "asc"));
        is_fault(
            order,
            &code.replace("NAME", "ascending"),
            "order is never ascending",
        );
        is_quiet("order: z.string()", &code.replace("NAME", "ascending"));
        is_quiet("order: z.enum(ORDERS)", &code.replace("NAME", "ascending"));
    }
    is_quiet(order, "return args.order === \"\" ? up() : down();");
}

/// The same for a JSON schema and code that picks the tool by its name.
#[test]
fn a_json_schema_says_it_too() {
    let source = |code: &str| {
        format!(
            r#"
const tools = [
  {{ name: "search", description: "s", input_schema: {{ type: "object", properties: {{ text: {{ type: "string" }}, tags: {{ type: "array" }}, order: {{ type: "string", enum: ["asc", "desc"] }} }}, required: ["tags", "order"] }} }},
];
export async function answer(messages) {{
  const response = await client.messages.create({{ messages, tools }});
  for (const block of response.content) {{
    if (block.type !== "tool_use") continue;
    const args = block.input;
    switch (block.name) {{
      case "search": {code}
      default: throw new Error(block.name);
    }}
  }}
}}
"#
        )
    };
    let one = |code: &str| compared(&[("src/a.ts", &source(code))]);
    let right = "return find(args.text?.trim(), args.tags.map(low), args.order === \"asc\");";
    assert_eq!(one(right).lines(), [""; 0]);
    for (from, to, part) in [
        ("text?.", "text.", "may lack text"),
        (
            "tags.map(low)",
            "tags.split(\",\")",
            "tags is a list, not split",
        ),
        ("\"asc\"", "\"up\"", "order is never up"),
    ] {
        let found = one(&right.replace(from, to));
        let said = lines(&found);
        assert_eq!(said.len(), 1, "{to}: {:#?}", found.lines());
        assert!(said[0].contains(part), "{said:?}");
    }
}

/// The grammar stumbles over the types of a tagged template, and no code is missing for it.
#[test]
fn a_template_with_types_in_front_of_it_leaves_the_file_whole() {
    let field = "port: z.string()";
    is_quiet(field, "return db.run(sql<Row[]>`select ${args.port}`);");
    is_fault(
        field,
        "return db.run(sql<Row[]>`select ${args.harbour}`);",
        "search needs harbour [port]",
    );
}
