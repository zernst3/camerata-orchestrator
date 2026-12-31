//! A tool of the package `ai` in two halves: what the model is told in one file, and
//! `tool({ ...half, execute })` in another.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn app(told: &str, name: &str, spread: &str, code: &str) -> Compared {
    let halves = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
export const moorShape = tool({{ description: "m", inputSchema: z.object({{ {told} }}) }});
export const shapes = {{ moor: moorShape }};
"#
    );
    let tools = format!(
        r#"
import {{ tool, streamText }} from "ai";
import {{ moorShape }} from "./halves";
import {{ more }} from "elsewhere";
export const tools = {{
  {name}: tool({{ {spread}, execute: async (input) => {code} }}),
}};
export const run = (messages) => streamText({{ model: "m", messages, tools }});
"#
    );
    compared(&[("src/halves.ts", &halves), ("src/tools.ts", &tools)])
}

const TOLD: &str = "berth: z.string(), days: z.number().optional()";
const CODE: &str = "harbour.moor(input.berth.trim(), input.days ?? 1)";

#[test]
fn both_halves_are_one_tool() {
    let found = app(TOLD, "moor", "...moorShape", CODE);
    assert_eq!(
        (found.agree, lines(&found), found.not_compared.len()),
        (1, vec![], 0)
    );
}

#[test]
fn a_field_that_only_one_half_knows_is_a_fault() {
    for (told, code, field) in [
        (
            "place: z.string(), days: z.number().optional()",
            CODE,
            "berth",
        ),
        (
            TOLD,
            "harbour.moor(input.berth.trim(), input.days.toFixed())",
            "days",
        ),
    ] {
        let found = lines(&app(told, "moor", "...moorShape", code));
        assert!(
            !found.is_empty() && found.iter().any(|line| line.contains(field)),
            "{field}: {found:?}"
        );
    }
}

#[test]
fn what_is_not_shown_stays_open() {
    // What code out of sight makes of the half is not known.
    let found = app(TOLD, "moor", "...more(moorShape)", CODE);
    assert_eq!((lines(&found), found.agree), (vec![], 0));
    assert!(!found.not_compared.is_empty());
    // The half stands under a name that no code has.
    let found = app(TOLD, "tie_up", "...moorShape", CODE);
    assert!(
        found.differences.len() + found.not_compared.len() > 0,
        "the other name is passed over"
    );
}
