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
function signEither(data) {{ if (isOpen()) {{ data.user = current(); }} else {{ data.user = guest(); }} }}
function signOrReturn(data) {{ if (isOpen()) {{ data.user = current(); }} else {{ return; }} }}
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
def sign_either(data):
    if is_open():
        data["user"] = current()
    else:
        data["user"] = guest()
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
fn is_silent(path: &str, source: &str, body: &str) {
    let found = compare(&ends(&[(path, source)]));
    assert_eq!((found.lines(), found.agree), (Vec::new(), 1), "{body}");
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
    let source = python("args.pop(\"limit\", None)\nload(args[\"order_id\"])");
    assert_eq!(run_in_python(&source), ["find(order_id!)"]);
    // In Python this fails when the field is not there.
    let source = python("del args[\"limit\"]\nload(args[\"order_id\"])");
    assert_eq!(run_in_python(&source), ["find(limit!, order_id!)"]);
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
    // Each way sets it or leaves.
    for body in [
        "if (user) { args.user = user; } else { args.user = guest(); }",
        "if (user) args.user = user; else throw new Error(\"who\");",
        "if (user) { args.user = user; } else { return; }",
        "if (!user) { note(); continue; } else { args.user = user; }",
        "if (user) { args.user = user; } else if (isOpen()) { args.user = guest(); } else { return; }",
        "switch (user.kind) { case \"a\": case \"b\": args.user = user; break; case \"c\": return; default: args.user = guest(); }",
        "if (user) { args = { user, ...args }; } else { args = { user: guest(), ...args }; }",
        "if (user) { args = { user, ...args }; } else { args.user = guest(); }",
        "if (user) { args.user = user; } else { args = { ...args, lang }; args.user = guest(); }",
        "user ? (args.user = user) : (args.user = guest());",
        "try { args.user = current(); } catch { args.user = guest(); }",
        "try { if (user) { args.user = user; } else { args.user = guest(); } } finally { note(); }",
        "signEither(args);",
        "if (user) { args.user = user; } else { process.exit(1); }",
        "if (user) { args.user = user; } else { note(); process.exit(1); }",
    ] {
        let body = format!("{body} load(args.order_id, args.user.id);");
        is_silent("a.ts", &ecma(&body), &body);
    }
    for body in [
        "if user:\n    args[\"user\"] = user\nelse:\n    raise ValueError(user)",
        "if user:\n    args[\"user\"] = user\nelse:\n    continue",
        "if user:\n    args[\"user\"] = user\nelif is_open():\n    args[\"user\"] = guest()\nelse:\n    return",
        "if user:\n    args = {\"user\": user, **args}\nelse:\n    args = {\"user\": guest(), **args}",
        "if user:\n    args[\"user\"] = user\n    args |= {\"lang\": lang}\nelse:\n    raise ValueError(user)",
        "if user:\n    args |= {\"user\": user}\nelse:\n    raise ValueError(user)",
        "if user:\n    args.update(user=user)\nelse:\n    args[\"user\"] = guest()",
        "match user:\n    case None:\n        args[\"user\"] = guest()\n    case _:\n        args[\"user\"] = user",
        "try:\n    args[\"user\"] = current()\nexcept KeyError:\n    args[\"user\"] = guest()",
        "sign_either(args)",
        "if user:\n    args[\"user\"] = user\nelse:\n    sys.exit(1)",
        "match user:\n    case None:\n        args[\"user\"] = guest()\n    case other:\n        args[\"user\"] = other",
    ] {
        let body = format!("{body}\nload(args[\"order_id\"], args[\"user\"])");
        is_silent("a.py", &python(&body), &body);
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
        "if (user) { args.user = user; } else { note(); } load(args.order_id, args.user.id);",
        "if (user) { args.user = user; } else if (isOpen()) { args.user = guest(); } load(args.order_id, args.user.id);",
        "switch (user.kind) { case \"a\": args.user = user; break; case \"b\": args.user = guest(); } load(args.order_id, args.user.id);",
        "switch (user.kind) { case \"a\": if (isOpen()) break; args.user = user; break; default: args.user = guest(); } load(args.order_id, args.user.id);",
        "switch (user.kind) { case \"a\": note(); break; default: args.user = guest(); } load(args.order_id, args.user.id);",
        "if (user) { args.user = user; } else { args = { ...args }; } load(args.order_id, args.user.id);",
        "if (user) { args.user = user; } else { args.user = guest(); args = JSON.parse(call.function.arguments); } load(args.order_id, args.user.id);",
        "for (const one of user.all) { if (one) { args.user = one; } else { break; } } load(args.order_id, args.user.id);",
        "signOrReturn(args); load(args.order_id, args.user.id);",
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
                .contains("the code may set `user` itself"),
            "{body}: {lines:?}"
        );
    }
    for body in [
        "if is_open():\n    args[\"user\"] = user\nload(args[\"order_id\"], args[\"user\"])",
        "sign_some(args)\nload(args[\"order_id\"], args[\"user\"])",
        // A constant, a type and a condition take only some values.
        "match user.kind:\n    case Kind.GUEST:\n        args[\"user\"] = guest()\nload(args[\"order_id\"], args[\"user\"])",
        "match user:\n    case True:\n        args[\"user\"] = guest()\nload(args[\"order_id\"], args[\"user\"])",
        "match user:\n    case other if other.id:\n        args[\"user\"] = guest()\nload(args[\"order_id\"], args[\"user\"])",
        // Only a list of that length, whatever the names are.
        "match kind, user:\n    case \"guest\", _:\n        args[\"user\"] = guest()\n    case other, None:\n        args[\"user\"] = other\nload(args[\"order_id\"], args[\"user\"])",
        "match user:\n    case None:\n        args[\"user\"] = guest()\n    case a, b:\n        args[\"user\"] = a\nload(args[\"order_id\"], args[\"user\"])",
        "match kind, user:\n    case \"guest\", _:\n        args[\"user\"] = guest()\n    case _, None:\n        args[\"user\"] = kind\nload(args[\"order_id\"], args[\"user\"])",
        "match user:\n    case None:\n        args[\"user\"] = guest()\n    case a,:\n        args[\"user\"] = a\nload(args[\"order_id\"], args[\"user\"])",
        "if user:\n    args[\"user\"] = user\nelse:\n    note.exit(1)\nload(args[\"order_id\"], args[\"user\"])",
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

/// The model's wish is lost, however well the code does without it.
#[test]
fn another_spelling_of_a_field_nobody_reads_is_for_a_person_with_or_without_a_default() {
    let limit = |source: String| {
        source
            .replace(
                r#"{ order_id: { type: "string" } }"#,
                r#"{ order_id: { type: "string" }, max_results: { type: "number" } }"#,
            )
            .replace(
                r#"{"order_id": {"type": "string"}}"#,
                r#"{"order_id": {"type": "string"}, "max_results": {"type": "number"}}"#,
            )
    };
    let is_held = |path: &str, source: &str, body: &str, verb: &str| {
        let lines = compare(&ends(&[(path, source)])).lines();
        let [line] = &lines[..] else {
            panic!("{body}: {lines:?}");
        };
        let start = format!("For a person to decide: `find` {verb} `maxResults` in {path}:");
        assert!(line.starts_with(&start), "{body}: {line}");
        assert!(line.contains("but `max_results`, which the code does not read"));
        assert!(line.ends_with("The two names differ only in spelling."));
    };
    for (body, verb) in [
        (
            "load(args.order_id, Number(args.maxResults) || 10);",
            "reads",
        ),
        (
            "load(args.order_id, parseInt(args.maxResults, 10) || 10);",
            "reads",
        ),
        (
            "load(args.order_id, args.maxResults > 0 ? args.maxResults : 10);",
            "reads",
        ),
        (
            "load(args.order_id, Number.isFinite(args.maxResults) ? args.maxResults : 10);",
            "reads",
        ),
        (
            "args.maxResults ||= 10; load(args.order_id, args.maxResults);",
            "reads",
        ),
        ("load(args.order_id, args.maxResults ?? 10);", "reads"),
        ("load(args.order_id, args.maxResults * 2);", "needs"),
    ] {
        is_held("a.ts", &limit(ecma(body)), body, verb);
        // Without such a partner a default stays silent.
        let other = body.replace("maxResults", "limit");
        let (faults, lines) = said("a.ts", &limit(ecma(&other)));
        assert_eq!(
            faults.len(),
            usize::from(verb == "needs"),
            "{other}: {lines:?}"
        );
    }
    for (body, verb) in [
        ("with contextlib.suppress(KeyError):\n    more(args[\"maxResults\"])\nload(args[\"order_id\"])", "reads"),
        ("load(args[\"order_id\"], args.get(\"maxResults\", 10))", "reads"),
        ("load(args[\"order_id\"], args[\"maxResults\"])", "needs"),
    ] {
        let source = python(body).replacen("import json", "import contextlib\nimport json", 1);
        is_held("a.py", &limit(source), body, verb);
    }
    // Both spellings are read, or the code gives the other one itself.
    for body in [
        "load(args.order_id, args.max_results ?? args.maxResults ?? 10);",
        "args.maxResults = args.max_results; load(args.order_id, args.maxResults);",
    ] {
        let lines = compare(&ends(&[("a.ts", &limit(ecma(body)))])).lines();
        assert!(lines.is_empty(), "{body}: {lines:?}");
    }
}
