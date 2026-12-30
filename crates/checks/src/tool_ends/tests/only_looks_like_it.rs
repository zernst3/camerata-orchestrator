//! Code that is correct and only looks like a fault, each beside the fault it looks like.

use super::compare_ecma::{compared, lines};

const TS: &str = r#"
import { tool } from "ai";
import { z } from "zod";
export const tools = {
  sendAll: tool({
    description: "b",
    inputSchema: z.object({ method: z.enum(["GET", "PUT"]), berth: z.string(), sure: z.boolean().optional(), place: z.string().optional() }),
    execute: async (PARAMETERS) => { BODY },
  }),
};
function placed(place: unknown) { if (typeof place !== "string") throw new Error("no place"); return place; }
"#;

const PY: &str = r#"
import json
from openai import OpenAI
TOOLS = [{"type": "function", "function": {"name": "send_all", "description": "b", "parameters": {"type": "object", "properties": {"method": {"type": "string", "enum": ["GET", "PUT"]}, "berth": {"type": "string"}, "sure": {"type": "boolean"}, "place": {"type": "string"}}, "required": ["method", "berth"]}}}]
def send_all(args):
BODY
def turn(messages):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        if t.function.name == "send_all":
            messages.append({"role": "tool", "content": json.dumps(send_all(args))})
"#;

/// Certain, for a person, open, and all that is said.
type Told = (usize, usize, usize, String);

fn told(file: &str, source: &str) -> Told {
    let found = compared(&[(file, source)]);
    let beside = found.notes.iter().chain(&found.unread);
    let beside = beside.map(|note| note.reason.clone());
    let said: Vec<String> = lines(&found).into_iter().chain(beside).collect();
    (
        found.differences.len(),
        found.held.len(),
        found.not_compared.len(),
        said.join("\n"),
    )
}

fn ts(parameters: &str, body: &str) -> Told {
    let source = TS.replace("PARAMETERS", parameters).replace("BODY", body);
    told("a.ts", &source)
}

fn py(body: &str) -> Told {
    let body: Vec<String> = body.lines().map(|line| format!("    {line}")).collect();
    told("a.py", &PY.replace("BODY", &body.join("\n")))
}

fn assert_is(found: &Told, expected: (usize, usize, usize)) {
    assert_eq!((found.0, found.1, found.2), expected, "{}", found.3);
}

/// `HEAD` in a list of what has no body does no harm. Alone, it is the one the code waits for.
#[test]
fn a_text_more_among_those_left_out() {
    let uses = "return db.send(input.method, input.berth);";
    let found = ts(
        "input",
        &format!("if (input.method !== \"GET\" && input.method !== \"HEAD\") db.open(); {uses}"),
    );
    assert_is(&found, (0, 0, 0));
    assert!(found.3.contains("leaves out `HEAD`"), "{}", found.3);
    for test in [
        "input.method !== \"HEAD\"",
        "input.method === \"HEAD\"",
        "input.method !== \"HEAD\" && input.berth !== \"GET\"",
        "input.method !== \"HEAD\" && input.method !== \"POST\"",
    ] {
        assert_is(
            &ts("input", &format!("if ({test}) db.open(); {uses}")),
            (1, 0, 0),
        );
    }
    let uses = "return db.send(args[\"method\"], args[\"berth\"])";
    let found = py(&format!(
        "if args[\"method\"] != \"GET\" and args[\"method\"] != \"HEAD\":\n    db.open()\n{uses}"
    ));
    assert_is(&found, (0, 0, 0));
    assert!(found.3.contains("leaves out `HEAD`"), "{}", found.3);
    for test in [
        "args[\"method\"] != \"HEAD\"",
        "args[\"method\"] == \"HEAD\"",
        "args[\"method\"] != \"HEAD\" and args[\"berth\"] != \"GET\"",
    ] {
        assert_is(
            &py(&format!("if {test}:\n    db.open()\n{uses}")),
            (1, 0, 0),
        );
    }
}

/// `{ place = "." }` never comes without one.
#[test]
fn a_default_in_the_parameters_is_no_refusal() {
    let body = "return db.send(method, berth, placed(PLACE));";
    for (parameters, place) in [
        ("{ method, berth, place = \".\" }", "place"),
        ("{ method, berth, place: at = \".\" }", "at"),
    ] {
        assert_is(&ts(parameters, &body.replace("PLACE", place)), (0, 0, 0));
    }
    for (parameters, place) in [
        ("{ method, berth, place }", "place"),
        ("{ method, berth, place: at }", "at"),
    ] {
        assert_is(&ts(parameters, &body.replace("PLACE", place)), (0, 1, 0));
    }
}

/// The same in Python, where the value may be filled in on the way.
#[test]
fn a_value_that_is_filled_in_before_it_is_checked() {
    let body = |place: &str| {
        format!("def placed(place):\n    if not isinstance(place, str):\n        raise ValueError(\"no place\")\n    return place\nreturn db.send(args[\"method\"], args[\"berth\"], placed({place}))")
    };
    for place in ["args.get(\"place\", \".\")", "args.get(\"place\") or \".\""] {
        assert_is(&py(&body(place)), (0, 0, 0));
    }
    assert_is(&py(&body("args.get(\"place\")")), (0, 1, 0));
}

/// What the model said may be put into a message that gets more keys later.
#[test]
fn a_message_that_grows() {
    let source = |made: &str| {
        let loop_starts = "    for t in r.choices[0].message.tool_calls:";
        let kept = format!("    message = {made}\n    if db.keeps:\n        message[\"output\"] = db.output\n    messages.append(message)\n{loop_starts}");
        PY.replace(
            "BODY",
            "    return db.send(args[\"method\"], args[\"berth\"])",
        )
        .replace(loop_starts, &kept)
    };
    let calls = "\"tool_calls\": r.choices[0].message.tool_calls";
    assert_is(
        &told(
            "a.py",
            &source(&format!("{{\"role\": \"assistant\", {calls}}}")),
        ),
        (0, 0, 0),
    );
    assert_is(
        &told("a.py", &source(&format!("{{\"kept\": 1, {calls}}}"))),
        (0, 0, 1),
    );
}

/// What the code refuses only for some things of its own no schema can say.
#[test]
fn a_refusal_that_hangs_on_something_else() {
    let refuses = "if (!input.place) throw new Error(\"no place\");";
    let uses = "return db.send(input.method, input.berth);";
    assert_is(&ts("input", &format!("{refuses} {uses}")), (0, 1, 0));
    for around in [
        "if (db.isFolder) { REFUSES }",
        "if (db.isFile) { db.open(); } else { REFUSES }",
    ] {
        let found = ts(
            "input",
            &format!("{} {uses}", around.replace("REFUSES", refuses)),
        );
        assert_is(&found, (0, 0, 0));
        assert!(
            found
                .3
                .contains("at times the code refuses the call without `place`"),
            "{}",
            found.3
        );
    }
    // Once more without a condition, and it counts.
    assert_is(
        &ts(
            "input",
            &format!("if (db.isFolder) {{ {refuses} }} {refuses} {uses}"),
        ),
        (0, 1, 0),
    );
    let refuses = "if not args.get(\"place\"):\n    raise ValueError(\"no place\")";
    let uses = "return db.send(args[\"method\"], args[\"berth\"])";
    assert_is(&py(&format!("{refuses}\n{uses}")), (0, 1, 0));
    let inner = refuses.replace("\n", "\n    ");
    let found = py(&format!("if db.is_folder:\n    {inner}\n{uses}"));
    assert_is(&found, (0, 0, 0));
    assert!(
        found
            .3
            .contains("at times the code refuses the call without `place`"),
        "{}",
        found.3
    );
}

/// An answer with all arguments loses none of them.
#[test]
fn all_arguments_in_the_answer() {
    for answer in [
        "{ plan: { ...input, sure: input.sure ?? false } }",
        "[input, input.sure]",
        "{ ...input, at: input.method }",
    ] {
        let found = ts("input", &format!("return {answer};"));
        assert_is(&found, (0, 0, 0));
        assert!(!found.3.contains("never reads"), "{}", found.3);
    }
    let found = ts("input", "return { plan: input.method };");
    assert!(
        found.3.contains("`berth`") && found.3.contains("never reads"),
        "{}",
        found.3
    );
    // A field the model does not know stays one.
    assert_is(
        &ts("input", "return { ...input, at: input.harbour.trim() };"),
        (1, 0, 0),
    );
    let found = py("return {\"plan\": {**args, \"at\": args[\"method\"]}}");
    assert_is(&found, (0, 0, 0));
    assert!(!found.3.contains("never reads"), "{}", found.3);
    let found = py("return {\"plan\": args[\"method\"]}");
    assert!(
        found.3.contains("`berth`") && found.3.contains("never reads"),
        "{}",
        found.3
    );
    assert_is(&py("return {**args, \"at\": args[\"harbour\"]}"), (1, 0, 0));
}
