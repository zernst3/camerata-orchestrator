//! Fields with a default, fields that the code tidies up, and fields that it sets itself.

use super::{ends, run_in, run_in_python};
use crate::tool_ends::compare::compare;

/// The code of one tool `find` in TypeScript.
fn ecma(body: &str) -> String {
    format!(
        r#"
import OpenAI from "openai";
const client = new OpenAI();
const tools = [{{ type: "function", function: {{ name: "find", parameters: {{ type: "object", properties: {{ order_id: {{ type: "string" }} }}, required: ["order_id"] }} }} }}];
export async function answer(message, user) {{
  const response = await client.chat.completions.create({{ tools, messages: [message] }});
  for (const call of response.choices[0].message.tool_calls) {{
    if (call.function.name === "find") {{
      let args = JSON.parse(call.function.arguments);
      {body}
    }}
  }}
}}
function atMost(value) {{ return Math.min(Number(value) || 10, 50); }}
function limited(value = 10) {{ return db.find(value); }}
function sign(data) {{ data.user = current(); }}
function signSome(data) {{ if (isOpen()) data.user = current(); }}
"#
    )
}

/// The same in Python.
fn python(body: &str) -> String {
    let body: String = body.lines().map(|l| format!("            {l}\n")).collect();
    format!(
        r#"
import json
from openai import OpenAI
client = OpenAI()
tools = [{{"type": "function", "function": {{"name": "find", "parameters": {{"type": "object", "properties": {{"order_id": {{"type": "string"}}}}, "required": ["order_id"]}}}}}}]
def answer(message, user):
    response = client.chat.completions.create(tools=tools, messages=[message])
    for call in response.choices[0].message.tool_calls:
        if call.function.name == "find":
            args = json.loads(call.function.arguments)
{body}
def sign(data):
    data["user"] = current()
def sign_some(data):
    if is_open():
        data["user"] = current()
"#
    )
}

/// The lines that name a fault, and all lines.
fn said(path: &str, source: &str) -> (Vec<String>, Vec<String>) {
    let lines = compare(&ends(&[(path, source)])).lines();
    let faults = lines.iter().filter(|line| line.contains("`find` needs `"));
    (faults.cloned().collect(), lines)
}

#[track_caller]
fn no_fault(path: &str, source: &str, body: &str) {
    let (faults, lines) = said(path, source);
    assert!(faults.is_empty(), "{body}: {lines:?}");
}

#[test]
fn a_default_behind_a_conversion_is_a_default() {
    for (body, limit) in [
        ("load(args.order_id, parseInt(args.limit, 10) || 10);", '?'),
        ("load(args.order_id, Number(args.limit) || 10);", '?'),
        ("load(args.order_id, +args.limit || 10);", '?'),
        ("load(args.order_id, Math.min(Number(args.limit) || 10, 50));", '?'),
        ("load(args.order_id, Math.min(args.limit || 10, 50));", '?'),
        ("load(args.order_id, Number.isFinite(args.limit) ? args.limit : 10);", '?'),
        ("const limit = parseInt(args.limit, 10); load(args.order_id, limit || 10);", '?'),
        ("const limit = Number(args.limit); load(args.order_id, Number.isNaN(limit) ? 10 : limit);", '?'),
        ("load(args.order_id, atMost(args.limit));", '?'),
        ("load(args.order_id, args.limit > 0 ? args.limit : 10);", '<'),
        ("load(args.order_id, Number(args.limit) > 0 ? Number(args.limit) : 10);", '<'),
        ("if (args.limit > 0) load(args.limit); else load(10); load(args.order_id);", '<'),
        ("load(args.order_id, args.limit > 0 && args.limit < 99 ? args.limit : 10);", '<'),
        // Without it nothing is done. Nobody can tell whether that is right.
        ("if (args.limit > 0) load(args.limit); load(args.order_id);", '~'),
        ("if (args.limit > 0 && user) load(args.limit); load(args.order_id);", '~'),
        ("args.limit > 0 && load(args.limit); load(args.order_id);", '~'),
        ("const many = args.limit > 0; load(args.order_id, many);", '~'),
        // `??` does not replace what is not a number, and `||` not the text "undefined".
        ("load(args.order_id, Number(args.limit) ?? 10);", '~'),
        ("load(args.order_id, String(args.limit) || \"10\");", '~'),
        ("load(args.order_id, limited(Number(args.limit)));", '~'),
    ] {
        let source = ecma(body);
        let expected = format!("find(limit{limit}, order_id~)");
        let found = run_in(&source).join(" ").replace("order_id!", "order_id~");
        assert_eq!(found, expected, "{body}");
        no_fault("a.ts", &source, body);
    }
}

#[test]
fn a_conversion_without_a_default_needs_the_field() {
    for body in [
        "load(args.order_id, parseInt(args.limit, 10));",
        "load(args.order_id, Number(args.limit) * 2);",
        "load(args.order_id, Math.min(args.limit, 50));",
        "const limit = parseInt(args.limit, 10); load(args.order_id, limit);",
        "if (!(args.limit > 0)) throw new Error(\"limit\"); load(args.order_id);",
        "load(args.order_id, args.limit.trim() || \"10\");",
    ] {
        let source = ecma(body);
        let found = run_in(&source).join(" ");
        assert!(found.contains("limit!"), "{body}: {found}");
        let (faults, lines) = said("a.ts", &source);
        assert_eq!(faults.len(), 1, "{body}: {lines:?}");
    }
}

#[test]
fn a_field_that_is_taken_away_is_not_read() {
    let source = ecma("delete args.limit; load(args.order_id);");
    assert_eq!(run_in(&source), ["find(order_id!)"]);
    no_fault("a.ts", &source, "delete");
    let source = python("del args[\"limit\"]\nload(args[\"order_id\"])");
    assert_eq!(run_in_python(&source), ["find(order_id!)"]);
}

#[test]
fn keys_asked_for_one_after_another_in_python() {
    let load = "load(args[\"limit\"], args[\"order_id\"])";
    let missing = "missing = [k for k in (\"limit\", \"order_id\") if k not in args]";
    for (body, mark) in [
        (
            format!("if all(k in args for k in (\"limit\", \"order_id\")):\n    {load}"),
            '?',
        ),
        (
            format!("import contextlib\nwith contextlib.suppress(KeyError):\n    {load}"),
            '?',
        ),
        (format!("{missing}\nif missing:\n    continue\n{load}"), '~'),
        (
            format!(
                "if not all(k in args for k in (\"limit\", \"order_id\")):\n    continue\n{load}"
            ),
            '~',
        ),
    ] {
        let source = python(&body);
        let expected = format!("find(limit{mark}, order_id{mark})");
        assert_eq!(run_in_python(&source), [expected], "{body}");
        no_fault("a.py", &source, &body);
    }
    // Without the field it fails.
    for body in [
        format!("{missing}\nif missing:\n    raise ValueError(missing)\n{load}"),
        format!("assert all(k in args for k in (\"limit\", \"order_id\"))\n{load}"),
        format!("for k in (\"limit\", \"order_id\"):\n    if k not in args:\n        raise ValueError(k)\n{load}"),
        format!("if all(k in args for k in (\"note\", \"order_id\")):\n    {load}"),
    ] {
        let (faults, lines) = said("a.py", &python(&body));
        assert_eq!(faults.len(), 1, "{body}: {lines:?}");
    }
}

#[test]
fn a_field_that_is_tidied_up_is_read() {
    for body in [
        "args.order_id = args.order_id.trim(); load(args.order_id);",
        "args[\"order_id\"] = String(args.order_id); load(args.order_id);",
        "load(args.order_id); args.order_id = null;",
        "if (typeof args.order_id === \"number\") args.order_id = `${args.order_id}`; load(args.order_id);",
        "Object.assign(args, { order_id: args.order_id.trim() }); load(args.order_id);",
        "args = { ...args, order_id: args.order_id.trim() }; load(args.order_id);",
    ] {
        let source = ecma(body);
        let found = run_in(&source).join(" ");
        assert!(found.contains("order_id"), "{body}: {found}");
        let (faults, lines) = said("a.ts", &source);
        assert_eq!((faults.len(), lines.join(" ").contains("never reads")), (0, false), "{body}: {lines:?}");
    }
    for body in [
        "args[\"order_id\"] = args[\"order_id\"].strip()\nload(args[\"order_id\"])",
        "args.update(order_id=args[\"order_id\"].strip())\nload(args[\"order_id\"])",
        "load(args[\"order_id\"])\nargs[\"order_id\"] = None",
        "args = {**args, \"order_id\": args[\"order_id\"].strip()}\nload(args[\"order_id\"])",
    ] {
        let source = python(body);
        assert_eq!(run_in_python(&source), ["find(order_id!)"], "{body}");
        no_fault("a.py", &source, body);
    }
}

#[test]
fn a_wrong_name_that_is_tidied_up_is_a_fault() {
    for body in [
        "args.orderId = args.orderId.trim(); load(args.orderId);",
        "load(args.orderId.trim()); args.orderId = null;",
    ] {
        let (faults, lines) = said("a.ts", &ecma(body));
        assert_eq!(faults.len(), 1, "{body}: {lines:?}");
        let pair = "but `order_id`, which the code does not read";
        assert!(
            faults[0].contains("needs `orderId`") && faults[0].contains(pair),
            "{faults:?}"
        );
    }
    let body = "args[\"orderId\"] = args[\"orderId\"].strip()\nload(args[\"orderId\"])";
    let (faults, lines) = said("a.py", &python(body));
    assert_eq!(faults.len(), 1, "{lines:?}");
}

#[test]
fn a_field_the_code_adds_under_the_same_name_is_its_own() {
    for body in [
        "args = { user, ...args }; load(args.order_id, args.user.id);",
        "args = { ...args, user }; load(args.order_id, args.user.id);",
        "args.user = user; load(args.order_id, args.user.id);",
        "Object.assign(args, { user }); load(args.order_id, args.user.id);",
        "sign(args); load(args.order_id, args.user.id);",
        "if (isOpen()) { args.user = user; } else { args.user = guest(); } load(args.order_id, args.user.id);",
    ] {
        no_fault("a.ts", &ecma(body), body);
    }
    for body in [
        "args = {\"user\": user, **args}\nload(args[\"order_id\"], args[\"user\"])",
        "args[\"user\"] = user\nload(args[\"order_id\"], args[\"user\"])",
        "args |= {\"user\": user}\nload(args[\"order_id\"], args[\"user\"])",
        "sign(args)\nload(args[\"order_id\"], args[\"user\"])",
        "args.setdefault(\"user\", user)\nload(args[\"order_id\"], args[\"user\"])",
    ] {
        no_fault("a.py", &python(body), body);
    }
}

/// Neither "needs" nor silence: the model gives it, or the code does.
#[test]
fn a_field_the_code_sets_on_some_ways_cannot_be_told() {
    for body in [
        "if (isOpen()) args.user = user; load(args.order_id, args.user.id);",
        "if (isOpen()) args = { ...args, user }; load(args.order_id, args.user.id);",
        "signSome(args); load(args.order_id, args.user.id);",
    ] {
        let source = ecma(body);
        assert_eq!(run_in(&source), ["find(order_id!, user=)"], "{body}");
        let (faults, lines) = said("a.ts", &source);
        assert!(faults.is_empty(), "{body}: {lines:?}");
        assert!(
            lines
                .join(" ")
                .contains("the code sets `user` itself only on some ways"),
            "{body}: {lines:?}"
        );
    }
    for body in [
        "if is_open():\n    args[\"user\"] = user\nload(args[\"order_id\"], args[\"user\"])",
        "sign_some(args)\nload(args[\"order_id\"], args[\"user\"])",
    ] {
        let source = python(body);
        assert_eq!(run_in_python(&source), ["find(order_id!, user=)"], "{body}");
        no_fault("a.py", &source, body);
    }
    // In the other branch it is the model's alone.
    let source = ecma("if (isOpen()) { args.user = user; load(args.order_id); } else { load(args.order_id, args.user.id); }");
    assert_eq!(said("a.ts", &source).0.len(), 1);
}

#[test]
fn a_default_that_is_written_back_is_a_default() {
    for body in [
        "args.lang ||= \"en\"; load(args.order_id, args.lang);",
        "args.lang ??= \"en\"; load(args.order_id, args.lang);",
        "args.lang = args.lang || \"en\"; load(args.order_id, args.lang);",
    ] {
        let source = ecma(body);
        assert_eq!(
            run_in(&source).join(" ").replace('!', "~"),
            "find(lang?, order_id~)",
            "{body}"
        );
        no_fault("a.ts", &source, body);
    }
}
