//! Patterns inside a pattern: `const { berth, query: { sort, ...query } } = args`.

use super::compare_ecma::{compared, lines};

const TURN: &str = r#"
import OpenAI from "openai";
const tools: any = [
  { type: "function", function: { name: "drop_berth", description: "b", parameters: { type: "object", properties: { berth: { type: "string" }, query: { type: "object" }, rows: { type: "array" }, more: { type: "object" } }, required: ["berth", "query", "rows"] } } },
];
export async function turn(messages: any, db: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const t of r.choices[0].message.tool_calls) {
    const args = JSON.parse(t.function.arguments);
    if (t.function.name === "drop_berth") BODY
  }
}
CODE
"#;

/// Tools that agree, faults, and what is said beside them.
fn told(body: &str, code: &str) -> (usize, usize, usize, String) {
    let source = TURN.replace("BODY", body).replace("CODE", code);
    let found = compared(&[("a.ts", &source)]);
    let notes: Vec<_> = found
        .notes
        .iter()
        .map(|note| note.reason.as_str())
        .collect();
    let said = format!("{:?} {notes:?}", lines(&found));
    (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
        said,
    )
}

/// The same in the code itself and in a function that gets the arguments.
fn each(pattern: &str) -> [(usize, usize, usize, String); 3] {
    let uses = "db.save(berth.trim(), typeof sort, query)";
    [
        told(
            &format!("{{ const {pattern} = args; messages.push({uses}); }}"),
            "",
        ),
        told(
            "messages.push(save(args, db));",
            &format!("function save({pattern}: any, db: any) {{ return {uses}; }}"),
        ),
        told(
            "messages.push(save(args, db));",
            &format!("const save = ({pattern}: any, db: any) => {uses};"),
        ),
    ]
}

#[test]
fn a_pattern_inside_reads_its_field() {
    for (agree, faults, open, said) in each("{ berth, query: { sort, ...query }, rows: [first] }") {
        assert_eq!((agree, faults, open), (1, 0, 0), "{said}");
        assert!(!said.contains("never reads"), "{said}");
    }
    for (_, faults, open, said) in each("{ berth, search: { sort, ...query }, rows: [first] }") {
        assert_eq!((faults, open), (1, 0), "{said}");
        assert!(said.contains("search"), "{said}");
    }
}

#[test]
fn a_field_that_may_be_left_out_fails_there_without_a_default() {
    for (_, faults, _, said) in each("{ berth, query, rows, more: { sort } }") {
        assert_eq!(faults, 1, "{said}");
    }
    let later = told("{ const { berth, more } = args; const { sort } = more; messages.push(db.save(berth.trim(), sort)); }", "");
    assert_eq!(later.1, 1, "{}", later.3);
    let filled = told("{ const { berth, more } = args; const { sort } = more ?? {}; messages.push(db.save(berth.trim(), sort)); }", "");
    assert_eq!(filled.1, 0, "{}", filled.3);
    for (_, faults, open, said) in each("{ berth, query, rows, more: { sort } = {} }") {
        assert_eq!((faults, open), (0, 0), "{said}");
    }
}

#[test]
fn what_the_outer_pattern_hides_stays_open() {
    for (_, faults, open, said) in each("{ berth, [db.key]: { sort, ...query } }") {
        assert_eq!((faults, open), (0, 1), "{said}");
    }
}
