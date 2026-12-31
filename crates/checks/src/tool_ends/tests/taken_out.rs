//! A function that takes one field out of the arguments by its name, and a model that left the
//! field out: `text(args, "berth")`.

use super::compare_ecma::compared;

/// How many differences are certain, how many are for a person, how many are open, and the notes.
type Told = (usize, usize, usize, usize);

const CERTAIN: Told = (1, 0, 0, 0);
const FOR_A_PERSON: Told = (0, 1, 0, 0);
const NOTHING: Told = (0, 0, 0, 0);

fn told(function: &str, needed: bool, code: &str) -> Told {
    let required = if needed { "\"berth\"" } else { "" };
    let source = format!(
        r#"import {{ betaTool }} from "@anthropic-ai/sdk/helpers/beta/json-schema";
{function}
export const read = betaTool({{
  name: "read_berth",
  description: "d",
  inputSchema: {{ type: "object", properties: {{ kind: {{ type: "string" }}, berth: {{ type: "string" }} }}, required: [{required}] }},
  run: async (args) => {{ {code} }},
}});
export const other = betaTool({{
  name: "read_line",
  description: "d",
  inputSchema: {{ type: "object", properties: {{ line: {{ type: "string" }} }}, required: ["line"] }},
  run: async (args) => load({{ line: take(args, "line") }}),
}});
"#
    );
    let found = compared(&[("a.ts", &source)]);
    (
        found.differences.len(),
        found.held.len(),
        found.not_compared.len(),
        found.notes.len(),
    )
}

const GIVES_NOTHING: [&str; 5] = [
    "const take = (args: any, key: string) => args[key];",
    "function take(args: any, key: string) { const v = args[key]; return typeof v === \"string\" && v.trim() ? v : undefined; }",
    "function take(args: any, key: string) { const v = args[key]; if (typeof v !== \"string\") return undefined; return v.trim(); }",
    "function take(args: any, key: string) { if (!args || !(key in args)) return null; return args[key]; }",
    "function take(args: any, key: string, must = false) { const v = args[key]; if (must && !v) throw new Error(\"x\"); return v; }",
];
const THROWS: [&str; 2] = [
    "function take(args: any, key: string) { const v = args[key]; if (!v) throw new Error(`${key} is required`); return v; }",
    "function take(args: any, key: string) { const v = args[key]; if (typeof v !== \"string\" || !v.trim()) { throw new Error(\"bad\"); } return v; }",
];
/// It fails by itself, without a word of its own.
const BREAKS: &str = "const take = (args: any, key: string) => args[key].trim();";
const FILLS: [&str; 3] = [
    "const take = (args: any, key: string) => args[key] ?? \"quay\";",
    "const take = (args: any, key: string) => String(args[key] ?? \"\").trim();",
    "function take(args: any, key: string, other = \"quay\") { const v = args[key]; return v === undefined ? other : v; }",
];

const GIVES_UP: &str =
    "const b = take(args, \"berth\"); if (!b) throw new Error(\"berth is required\"); return load({ b });";
const USES: &str = "return load({ b: take(args, \"berth\").trim() });";
const USES_BY_NAME: &str = "const b = take(args, \"berth\"); return load({ b: b.trim() });";
const COPES: &str = "const b = take(args, \"berth\"); return b ? load({ b }) : load({});";

#[test]
fn what_the_function_gives_is_used_as_if_it_were_there() {
    for function in GIVES_NOTHING {
        assert_eq!(told(function, false, USES), CERTAIN, "{function}");
        assert_eq!(told(function, false, USES_BY_NAME), CERTAIN, "{function}");
        assert_eq!(told(function, false, GIVES_UP), FOR_A_PERSON, "{function}");
        assert_eq!(told(function, false, COPES), NOTHING, "{function}");
    }
}

#[test]
fn a_function_that_gives_up_itself_refuses_the_call() {
    for function in THROWS {
        for code in [USES, USES_BY_NAME, COPES] {
            assert_eq!(
                told(function, false, code),
                FOR_A_PERSON,
                "{function} {code}"
            );
        }
    }
}

#[test]
fn a_function_that_breaks_by_itself_takes_it_for_granted() {
    for code in [USES, USES_BY_NAME, COPES] {
        assert_eq!(told(BREAKS, false, code), CERTAIN, "{code}");
        assert_eq!(told(BREAKS, true, code), NOTHING, "{code}");
    }
}

/// Where the caller catches it and goes on, the field may be missing.
#[test]
fn an_error_that_is_caught_harms_nothing() {
    let caught = "let b = \"quay\"; try { b = take(args, \"berth\"); } catch { b = \"quay\"; } return load({ b });";
    for function in THROWS.into_iter().chain([BREAKS]) {
        assert_eq!(told(function, false, caught), NOTHING, "{function}");
    }
}

#[test]
fn a_field_the_model_must_give_may_be_taken_so() {
    for function in GIVES_NOTHING.into_iter().chain(THROWS).chain(FILLS) {
        for code in [GIVES_UP, USES, USES_BY_NAME, COPES] {
            assert_eq!(told(function, true, code), NOTHING, "{function} {code}");
        }
    }
}

#[test]
fn a_function_that_puts_something_there_takes_nothing_for_granted() {
    for function in FILLS {
        for code in [USES, USES_BY_NAME, COPES] {
            assert_eq!(told(function, false, code), NOTHING, "{function} {code}");
        }
    }
}

/// What the call gives beside the name decides.
#[test]
fn a_switch_of_the_call_counts() {
    let function = GIVES_NOTHING[4];
    let with = |switch: &str| COPES.replace("\"berth\")", &format!("\"berth\", {switch})"));
    assert_eq!(told(function, false, &with("true")), FOR_A_PERSON);
    assert_eq!(told(function, false, &with("false")), NOTHING);
    // Not shown, nothing is said about it.
    assert_eq!(told(function, false, &with("strict()")), NOTHING);
}

/// A tool of many actions needs a field for one of them, and its description cannot say so.
#[test]
fn it_counts_only_where_the_code_always_gets_there() {
    let one = "if (args.kind === \"a\") { return load({ b: take(args, \"berth\").trim() }); } return load({});";
    let (certain, person, open, _) = told(GIVES_NOTHING[0], false, one);
    assert_eq!((certain, person, open), (0, 0, 0));
    assert_eq!(told(THROWS[0], false, one), NOTHING);
}
