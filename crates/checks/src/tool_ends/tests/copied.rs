//! Arguments that go through a function of the app which gives them back or copies them.

use super::compare_ecma::{compared, lines};

const TURN: &str = r#"
import OpenAI from "openai";
const tools: any = [
  { type: "function", function: { name: "find_ship", description: "b", parameters: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } } },
  { type: "function", function: { name: "drop_berth", description: "b", parameters: { type: "object", properties: { berth: { type: "string" }, extra: { type: "object" } }, required: ["berth"] } } },
];
export async function turn(messages: any, db: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const t of r.choices[0].message.tool_calls) {
    const input = JSON.parse(t.function.arguments);
    switch (t.function.name) {
      case "find_ship": messages.push(await db.find(FIND)); break;
      case "drop_berth": messages.push(await db.drop(DROP)); break;
    }
  }
}
"#;

/// Tools that agree, faults, and what nobody can tell.
fn told(find: &str, drop: &str, more: &str) -> (usize, usize, usize) {
    let source = TURN.replace("FIND", find).replace("DROP", drop) + more;
    let found = compared(&[("a.ts", &source)]);
    (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
    )
}

fn said(find: &str, drop: &str, more: &str) -> String {
    let source = TURN.replace("FIND", find).replace("DROP", drop) + more;
    lines(&compared(&[("a.ts", &source)])).join("\n")
}

/// The ways to copy each field under its own name.
const COPIES: &[&str] = &[
    "const out: any = {}; for (const [k, v] of Object.entries(from)) { if (v == null) continue; out[k] = v; } return out;",
    "const out: any = {}; for (const k of Object.keys(from)) { if (from[k] != null) out[k] = from[k]; } return out;",
    "const out: any = {}; for (const k in from) { out[k] = from[k]; } return out;",
    "const out: any = {}; Object.entries(from).forEach(([k, v]) => { if (v != null) out[k] = v; }); return out;",
    "return Object.fromEntries(Object.entries(from).filter(([, v]) => v != null));",
    "return structuredClone(from);",
];

#[test]
fn a_copy_made_field_by_field_has_the_same_fields() {
    for copy in COPIES {
        let helper = format!("\nfunction clean(from: any) {{ {copy} }}\n");
        let of = |field: &str| {
            told(
                "input.harbour",
                &format!("clean(input).{field}.trim()"),
                &helper,
            )
        };
        assert_eq!(of("berth"), (2, 0, 0), "{copy}");
        assert_eq!(of("place"), (1, 1, 0), "{copy}");
    }
}

#[test]
fn a_copy_that_is_not_plain_is_not_taken_for_one() {
    let odd = [
        // Another name.
        "const out: any = {}; for (const [k, v] of Object.entries(from)) out[k.toUpperCase()] = v; return out;",
        // Asks for a field by its name.
        "const out: any = {}; for (const [k, v] of Object.entries(from)) { if (k === \"place\") out[k] = v; } return out;",
    ];
    for copy in odd {
        let helper = format!("\nfunction clean(from: any) {{ {copy} }}\n");
        let (_, faults, open) = told("input.harbour", "clean(input).berth.trim()", &helper);
        assert_eq!((faults, open), (0, 1), "{copy}");
    }
    // Other values under the same names: the code may have put one there.
    let helper = "\nfunction clean(from: any) { return Object.fromEntries(Object.entries(from).map(([k, v]) => [k, mended(v)])); }\n";
    assert_eq!(
        told("input.harbour", "clean(input).berth.trim()", helper).1,
        0
    );
    let (_, faults, open) = told("input.harbour", "clean(input).place.trim()", helper);
    assert_eq!((faults, open), (0, 1));
}

/// One function cleans the arguments of a tool and a part of those of another.
const SHARED: &str = "
function clean(from: any) {
  const out: any = { ...from };
  delete out.note;
  return out;
}
";

#[test]
fn what_a_shared_function_gives_is_what_the_call_hands_in() {
    let part = "input.harbour + clean(input.extra).colour.trim()";
    let of = |field: &str| told(part, &format!("clean(input).{field}.trim()"), SHARED);
    assert_eq!(of("berth").1, 0);
    assert_eq!(of("place").1, 1);
    // A key the function sets is no field that the model must give.
    let sets = SHARED.replace("delete out.note;", "out.place = \"east\";");
    assert_eq!(
        told(
            part,
            "clean(input).berth + clean(input).place.trim()",
            &sets
        )
        .1,
        0
    );
}

/// What the shared function reads itself belongs to the tool that hands in all of its arguments.
#[test]
fn what_a_shared_function_reads_is_told_for_each_tool() {
    let reads = |field: &str| {
        SHARED.replace(
            "delete out.note;",
            &format!("out.size = out.{field}.length;"),
        )
    };
    // `find_ship` hands in a part, and `place` is a field of that.
    let find = "input.harbour + clean(input.harbour)";
    let correct = said(find, "clean(input)", &reads("berth"));
    assert!(!correct.contains("find_ship"), "{correct}");
    let fault = said(find, "clean(input).berth", &reads("place"));
    assert!(fault.contains("drop_berth needs place"), "{fault}");
    assert!(!fault.contains("find_ship needs"), "{fault}");
}

/// The tool itself hands in both, so the field may be one of either.
#[test]
fn a_function_that_gets_the_arguments_and_a_part_of_them() {
    let reads = SHARED.replace("delete out.note;", "out.size = out.colour.length;");
    let source = TURN.replace("FIND", "input.harbour");
    let source = source.replace("DROP", "clean(input).berth + clean(input.extra)");
    let found = compared(&[("a.ts", &(source + &reads))]);
    assert!(found.differences.is_empty());
    let reasons: Vec<_> = found.not_compared.iter().map(|one| &one.reason).collect();
    assert_eq!(reasons.len(), 1);
    assert!(reasons[0].contains("also gets other objects than the arguments"));
}
