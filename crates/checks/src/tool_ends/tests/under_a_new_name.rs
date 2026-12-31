//! `({ kind: way }) => ..`: a field that gets another name where it comes in. What the code does
//! with the new name says whether it copes without the field.

use super::compare_ecma::compared;

/// How many are certain, how many are open.
fn counted(function: &str, required: &str) -> (usize, usize) {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
const client = new Anthropic();
const tools = [{{ name: "make_chart", description: "d", input_schema: {{ type: "object", properties: {{ title: {{ type: "string" }}, kind: {{ type: "string" }} }}, required: ["title"{required}] }} }}];
export {function}
const response = await client.messages.create({{ tools, messages }});
for (const block of response.content) if (block.type === "tool_use" && block.name === "make_chart") await make(block.input);
"#
    );
    let found = compared(&[("src/a.js", &source)]);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn a_new_name_that_copes_without_the_field_is_no_fault() {
    for body in [
        "const mode = way === \"web\" || (way === \"generate\" && can()) ? way : \"none\"; draw(mode);",
        "if (way === \"web\") draw(way);",
        "if (way) draw(way.trim());",
        "draw(way ?? \"none\");",
        "draw(title, way);",
        "const mode = [\"web\", \"generate\"].includes(way) ? way : \"none\"; draw(mode);",
    ] {
        for function in [
            format!("async function make({{ title, kind: way }}) {{ save(title); {body} }}"),
            format!("const make = async (given) => {{ const {{ title, kind: way }} = given; save(title); {body} }};"),
        ] {
            assert_eq!(counted(&function, "").0, 0, "{function}");
        }
    }
}

#[test]
fn a_new_name_that_fails_without_the_field_is_one() {
    for function in [
        "async function make({ title, kind: way }) { save(title); draw(way.trim()); }",
        "const make = async (given) => { const { title, kind: way } = given; save(title); draw(way.trim()); };",
        // A pattern under a field fails when the field is missing.
        "async function make({ title, kind: { way } }) { save(title); draw(way); }",
    ] {
        assert_eq!(counted(function, ""), (1, 0), "{function}");
        if !function.contains("{ way }") {
            assert_eq!(counted(function, ", \"kind\"").0, 0, "{function}");
        }
    }
}

/// A list that is asked whether it has the value is a comparison. A text that is searched for it
/// finds the word `undefined`, or not.
#[test]
fn a_list_that_is_asked_for_the_value_is_a_comparison() {
    for (body, expected) in [
        (
            "draw([\"web\", \"own\"].includes(kind) ? kind : \"none\");",
            (0, 0),
        ),
        ("draw(KINDS.includes(kind) ? kind : \"none\");", (0, 0)),
        ("if (new Set(KINDS).has(kind)) draw(title);", (0, 0)),
        ("if (title.includes(kind)) draw(title);", (0, 1)),
    ] {
        let function = format!(
            "const KINDS = [\"web\", \"own\"];\nasync function make({{ title, kind }}) {{ save(title); {body} }}"
        );
        assert_eq!(counted(&function, ""), expected, "{body}");
    }
}
