//! Which parameter of the code of a tool gets the arguments, when neither its name nor a call that
//! is understood says so.

use super::compare_ecma::{compared, lines};

fn told(fields: &str, needed: &str, code: &str) -> (Vec<String>, usize, usize) {
    let source = format!(
        r#"
import {{ api }} from "remote-kit";
const str = (description: string) => ({{ type: "string", description }});
export const TOOLS = [
  {{ name: "tides", description: "d", parameters: {{ type: "object", properties: {fields}, required: {needed} }}, run: {code} }},
];
export async function turn(calls: any[], signal: any) {{
  const call = api.collected(calls).find((one: any) => one.label);
  const tool = TOOLS.find((one) => one.name === call.label)!;
  return tool.run!(call.parsed, signal);
}}
"#
    );
    let found = compared(&[("a.ts", &source)]);
    (lines(&found), found.not_compared.len(), found.agree)
}

const FIELDS: &str = r#"{ port: str("p"), days: str("d") }"#;
const NEEDED: &str = r#"["port", "days"]"#;

#[test]
fn it_is_the_one_that_a_described_field_is_read_from() {
    for (right, wrong) in [
        (
            "async (a: any, signal: any) => look(a.port.trim(), a.days.trim(), signal)",
            "async (a: any, signal: any) => look(a.port.trim(), a.dayz.trim(), signal)",
        ),
        (
            "async (a: any) => { const { port, days } = a; return look(port.trim(), days.trim()); }",
            "async (a: any) => { const { port, dayz } = a; return look(port.trim(), dayz.trim()); }",
        ),
    ] {
        assert_eq!(told(FIELDS, NEEDED, right), (vec![], 0, 1), "{right}");
        let (found, open, agree) = told(FIELDS, NEEDED, wrong);
        assert_eq!((found.len(), open, agree), (1, 0, 0), "{wrong}");
        assert!(found[0].contains("dayz"), "{found:?}");
    }
}

#[test]
fn where_that_does_not_show_it_nobody_can_tell() {
    for code in [
        // No described field at all.
        "async (a: any, signal: any) => look(a.harbour.trim(), signal)",
        // One from each.
        "async (a: any, b: any) => look(a.port.trim(), b.dayz.trim())",
        // What stands around the call may have a field of this name as well.
        "async (context: any) => look(context.port.trim(), context.dayz.trim())",
        "async (context: any) => context.look()",
    ] {
        assert_eq!(told(FIELDS, NEEDED, code), (vec![], 1, 0), "{code}");
    }
}

#[test]
fn a_tool_without_a_field_needs_none() {
    let code = "async (context: any) => context.look()";
    assert_eq!(told("{}", "[]", code), (vec![], 0, 1));
    let code = "async (a: any) => look(a.port.trim())";
    assert_eq!(told("{}", "[]", code), (vec![], 1, 0));
}
