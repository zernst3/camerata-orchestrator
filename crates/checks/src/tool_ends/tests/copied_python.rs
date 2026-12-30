//! `copied` for Python: arguments that go through a function which gives them back or copies them.

use super::compare_ecma::compared;

const TURN: &str = r#"
import json
from openai import OpenAI

TOOLS = [
    {"type": "function", "function": {"name": "find_ship", "description": "b", "parameters": {"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]}}},
    {"type": "function", "function": {"name": "drop_berth", "description": "b", "parameters": {"type": "object", "properties": {"berth": {"type": "string"}, "extra": {"type": "object"}}, "required": ["berth"]}}},
]

def clean(source):
BODY

def turn(messages, db):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        if t.function.name == "find_ship":
            messages.append(db.find(FIND))
        elif t.function.name == "drop_berth":
            messages.append(db.drop(DROP))
"#;

const COPIES: &[&str] = &[
    "    return {k: v for k, v in source.items() if v is not None}",
    "    return {k: source[k] for k in source}",
    "    out = {}\n    for k, v in source.items():\n        if v is None:\n            continue\n        out[k] = v\n    return out",
    "    out = dict(source)\n    out.pop(\"note\", None)\n    return out",
    "    source = dict(source or {})\n    return source",
    "    return {**source, \"limit\": 10}",
];

struct Told {
    agree: usize,
    faults: usize,
    open: Vec<String>,
}

fn told(body: &str, find: &str, drop: &str) -> Told {
    let source = TURN
        .replace("BODY", body)
        .replace("FIND", find)
        .replace("DROP", drop);
    let found = compared(&[("a.py", &source)]);
    let open = found.not_compared.into_iter().map(|one| one.reason);
    Told {
        agree: found.agree,
        faults: found.differences.len(),
        open: open.collect(),
    }
}

/// The other tool hands in all of its arguments, or a part, or does not use the function.
const OTHERS: &[&str] = &[
    "args[\"harbour\"]",
    "clean(args[\"harbour\"])",
    "clean(args)[\"harbour\"]",
];

#[test]
fn a_copy_has_the_same_fields_whoever_else_makes_one() {
    for body in COPIES {
        for find in OTHERS {
            let correct = told(body, find, "clean(args)[\"berth\"]");
            assert_eq!((correct.agree, correct.faults), (2, 0), "{body} {find}");
            let fault = told(body, find, "clean(args)[\"place\"]");
            assert_eq!((fault.agree, fault.faults), (1, 1), "{body} {find}");
        }
    }
}

#[test]
fn a_copy_that_is_not_plain_is_not_taken_for_one() {
    for body in [
        "    return {k.upper(): v for k, v in source.items()}",
        "    return {k: v for k, v in source.items() if k in KNOWN}",
        "    out = {}\n    for k, v in source.items():\n        if k == \"place\":\n            out[k] = v\n    return out",
    ] {
        let found = told(body, "args[\"harbour\"]", "clean(args)[\"berth\"]");
        assert_eq!((found.faults, found.open.len()), (0, 1), "{body}");
    }
    // Other values under the same names: the code may have put one there.
    let body = "    return {k: mended(v) for k, v in source.items()}";
    assert_eq!(
        told(body, "args[\"harbour\"]", "clean(args)[\"berth\"]").agree,
        2
    );
    let found = told(body, "args[\"harbour\"]", "clean(args)[\"place\"]");
    assert_eq!((found.faults, found.open.len()), (0, 1));
}

#[test]
fn what_a_shared_function_reads_is_told_for_each_tool() {
    let body = |field: &str| {
        format!(
            "    text = source[\"{field}\"]\n    source[\"size\"] = len(text)\n    return source"
        )
    };
    let part = "clean(args[\"harbour\"])";
    let correct = told(&body("berth"), part, "clean(args)[\"size\"]");
    assert_eq!((correct.faults, correct.open.len()), (0, 0));
    let fault = told(&body("place"), part, "clean(args)[\"size\"]");
    assert_eq!((fault.faults, fault.open.len()), (1, 0));
    // The tool itself hands in both.
    let both = told(
        &body("colour"),
        "args[\"harbour\"]",
        "clean(args)[\"berth\"] + clean(args[\"berth\"])",
    );
    assert_eq!((both.faults, both.open.len()), (0, 1));
    assert!(
        both.open[0].contains("also gets other objects than the arguments"),
        "{:?}",
        both.open
    );
}

/// The left side of an operator is read like any other place, and only `=` writes to it.
#[test]
fn a_field_on_the_left_of_an_operator_is_read() {
    let plain = "    return source";
    for after in [" + \"x\"", " or \"x\"", " in KNOWN", " % 3"] {
        let correct = told(
            plain,
            "args[\"harbour\"]",
            &format!("args[\"berth\"]{after}"),
        );
        assert_eq!((correct.agree, correct.faults), (2, 0), "{after}");
        let fault = told(
            plain,
            "args[\"harbour\"]",
            &format!("args[\"place\"]{after}"),
        );
        assert_eq!((fault.agree, fault.faults), (1, 1), "{after}");
    }
    let body = "    source[\"place\"] = 1\n    return source";
    assert_eq!(
        told(body, "args[\"harbour\"]", "clean(args)[\"berth\"]").faults,
        0
    );
}

/// `args.pop("note", None)` by itself takes a field out. What it gives may be used as well.
#[test]
fn a_field_that_is_only_taken_out_is_not_read() {
    let body = "    source.pop(\"note\", None)\n    return source";
    assert!(told(body, "args[\"harbour\"]", "clean(args)[\"berth\"]")
        .open
        .is_empty());
    // `del` fails when the field is not there.
    let body = "    del source[\"place\"]\n    return source";
    assert_eq!(
        told(body, "args[\"harbour\"]", "clean(args)[\"berth\"]").faults,
        1
    );
    let body = "    source[\"size\"] = len(source.pop(\"note\"))\n    return source";
    assert_eq!(
        told(body, "args[\"harbour\"]", "clean(args)[\"berth\"]").faults,
        1
    );
}
