//! Names of fields that the app changes between the model and the code of a tool.

use super::ask::left;

/// `handler` reads the fields of `pause`, after `line` got the arguments ready.
fn app(line: &str, handler: &str) -> String {
    format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
import {{ camelizeKeys }} from "humps";
const client = new Anthropic();
const tools = [
  {{ name: "find", input_schema: {{ type: "object", properties: {{ card_number: {{ type: "string" }} }}, required: ["card_number"] }} }},
  {{ name: "pause", input_schema: {{ type: "object", properties: {{ member_id: {{ type: "string" }} }}, required: ["member_id"] }} }},
];
function run(name, input) {{
  {line}
  if (name === "find") return byCard(args.cardNumber);
  if (name === "pause") return stop({handler});
}}
export async function answer(messages) {{
  const reply = await client.messages.create({{ model: "m", messages, tools }});
  for (const block of reply.content) if (block.type === "tool_use") show(await run(block.name, block.input));
}}
"#
    )
}

const LINE: &str = "const args = camelizeKeys(input);";

fn find(converted: &str) -> String {
    format!("TOOL find\nPICKED AT a.js:11\nCALLED AT a.js:11\n{converted}\nREADS cardNumber needed AT a.js:11\n")
}

fn pause(converted: &str, read: &str) -> String {
    format!("TOOL pause\nPICKED AT a.js:12\nCALLED AT a.js:12\n{converted}\nREADS {read} needed AT a.js:12\n")
}

const FIND: &str = "CONVERTED AT a.js:10 FROM card_number TO cardNumber";
const PAUSE: &str = "CONVERTED AT a.js:10 FROM member_id TO memberId";

fn is_open(lines: &[String], tool: &str) -> bool {
    let start = format!("Can't tell whether both ends of `{tool}`");
    lines.iter().any(|line| line.starts_with(&start))
}

fn is_for_a_person(lines: &[String], tool: &str) -> bool {
    let start = format!("Likely a fault, for a person to check: `{tool}`");
    lines.iter().any(|line| line.starts_with(&start))
}

#[test]
fn a_read_counts_in_the_form_the_code_gets() {
    let source = app(LINE, "args.memberId");
    let found = left(
        &[("a.js", &source)],
        &(find(FIND) + &pause(PAUSE, "memberId")),
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_read_of_the_form_before_the_conversion_goes_to_a_person() {
    let source = app(LINE, "args.member_id");
    let found = left(
        &[("a.js", &source)],
        &(find(FIND) + &pause(PAUSE, "member_id")),
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(is_for_a_person(&found, "pause"), "{found:?}");
    assert!(found[0].contains("`memberId`"), "{found:?}");
}

#[test]
fn names_that_stay_beside_others_that_are_converted_go_to_a_person() {
    let source = app(LINE, "args.member_id");
    let answer = find(FIND) + &pause("NOT CONVERTED", "member_id");
    let found = left(&[("a.js", &source)], &answer);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(is_for_a_person(&found, "pause"), "{found:?}");
}

#[test]
fn another_spelling_counts_only_with_a_conversion() {
    let source = app(LINE, "args.memberId");
    let unnamed = "TOOL pause\nPICKED AT a.js:12\nCALLED AT a.js:12\nNOT CONVERTED\nREADS member_id needed AT a.js:12\n";
    let found = left(&[("a.js", &source)], &(find(FIND) + unnamed));
    assert!(is_open(&found, "pause"), "{found:?}");
    // The form asks for one of the two lines.
    let found = left(&[("a.js", &source)], &(find(FIND) + &pause("", "memberId")));
    assert!(is_open(&found, "pause"), "{found:?}");
}

#[test]
fn a_conversion_counts_only_between_the_arguments_and_the_code() {
    let last = "show(await run(block.name, block.input))";
    let refused = |instead: &str, at: &str| {
        let source = app("const args = fill(input);", "args.memberId").replace(last, instead);
        let converted = PAUSE.replace("a.js:10", at);
        let found = left(&[("a.js", &source)], &pause(&converted, "memberId"));
        assert!(is_open(&found, "pause"), "{instead} {at}: {found:?}");
    };
    // It calls nothing, or only reads the text of the arguments.
    refused(last, "a.js:9");
    refused(
        "show(await run(block.name, JSON.parse(block.input)))",
        "a.js:16",
    );
    // What it gives goes elsewhere.
    refused(
        "{ camelizeKeys(session); show(await run(block.name, block.input)); }",
        "a.js:16",
    );
    // It changes what the tool gave back.
    refused(
        "show(camelizeKeys(await run(block.name, block.input)))",
        "a.js:16",
    );
    // A new word for a field stands nowhere.
    let source = app(LINE, "args.id");
    let other = "CONVERTED AT a.js:10 FROM member_id TO id";
    let found = left(&[("a.js", &source)], &pause(other, "id"));
    assert!(is_open(&found, "pause"), "{found:?}");
}

#[test]
fn a_conversion_where_the_code_is_called_counts() {
    let source = app("const args = input;", "args.memberId").replace(
        "run(block.name, block.input)",
        "run(block.name, camelizeKeys(block.input))",
    );
    let at = |name: &str| name.replace("a.js:10", "a.js:16");
    let answer = find(&at(FIND)) + &pause(&at(PAUSE), "memberId");
    let found = left(&[("a.js", &source)], &answer);
    assert!(found.is_empty(), "{found:?}");
}

/// One tool in Python: `book` with the field `guestCount`.
fn python(before: &str, call: &str) -> String {
    format!(
        r#"import json
from openai import OpenAI
from pydantic import BaseModel, Field
from names import snake
client = OpenAI()
{before}
TOOLS = [{{"type": "function", "function": {{"name": "book", "parameters": {{"type": "object", "properties": {{"guestCount": {{"type": "integer"}}}}, "required": ["guestCount"]}}}}}}]
def turn(messages):
    reply = client.chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for call in reply.choices[0].message.tool_calls or []:
        if call.function.name == "book":
            {call}
"#
    )
}

#[test]
fn a_conversion_in_python_counts() {
    let read = |source: &str, at: u32, to: &str, called: u32, read: &str| {
        let answer = format!(
            "TOOL book\nPICKED AT a.py:11\nCALLED AT a.py:{called}\nCONVERTED AT a.py:{at} FROM guestCount TO {to}\nREADS {read}\n"
        );
        left(&[("a.py", source)], &answer)
    };
    let by_key = python(
        "",
        "args = {snake(key): value for key, value in json.loads(call.function.arguments).items()}\n            save(args[\"guest_count\"])",
    );
    let found = read(
        &by_key,
        12,
        "guest_count",
        13,
        "guest_count needed AT a.py:13",
    );
    assert!(found.is_empty(), "{found:?}");
    let class = python(
        "class Book(BaseModel):\n    guests: int = Field(alias=\"guestCount\")",
        "wanted = Book(**json.loads(call.function.arguments))\n            save(wanted.guests)",
    )
    .replace("\nTOOLS", "TOOLS");
    let class = class.replace("\"guestCount\")TOOLS", "\"guestCount\")\nTOOLS");
    let line = |text: &str| {
        let at = class.lines().position(|line| line.contains(text)).unwrap();
        u32::try_from(at + 1).unwrap()
    };
    let (made, saved) = (line("wanted = "), line("save(wanted"));
    let answer = |read: &str| {
        format!(
            "TOOL book\nPICKED AT a.py:{}\nCALLED AT a.py:{saved}\nCONVERTED AT a.py:{made} FROM guestCount TO guests\nREADS {read} needed AT a.py:{saved}\n",
            made - 1
        )
    };
    let found = left(&[("a.py", &class)], &answer("guests"));
    assert!(found.is_empty(), "{found:?}");
    // The class has no such name.
    let faulty = class.replace("save(wanted.guests)", "save(wanted.guest_count)");
    let found = left(&[("a.py", &faulty)], &answer("guest_count"));
    assert!(!found.is_empty(), "{found:?}");
}

#[test]
fn an_arrow_function_may_convert_where_the_code_is_called() {
    let run = |helper: &str, handler: &str, answer: &str| {
        let source = app("const args = input;", handler)
            .replace(
                "const client = new Anthropic();",
                &format!("const client = new Anthropic(); {helper}"),
            )
            .replace(
                "run(block.name, block.input)",
                "table[block.name](toCamel(block.input))",
            )
            .replace(
                "function run(name, input) {",
                "const table = { find: (args) => byCard(args.cardNumber),",
            )
            .replace("  const args = input;\n", "")
            .replace(
                "  if (name === \"find\") return byCard(args.cardNumber);\n",
                "",
            )
            .replace(
                "  if (name === \"pause\") return stop(",
                "  pause: (args) => stop(",
            )
            .replace(");\n}\nexport", "),\n};\nexport");
        left(&[("a.js", &source)], answer)
    };
    let answer = |read: &str| {
        format!(
            "TOOL find\nPICKED AT a.js:9\nCALLED AT a.js:14\nCONVERTED AT a.js:14 FROM card_number TO cardNumber\nREADS cardNumber needed AT a.js:9\nTOOL pause\nPICKED AT a.js:10\nCALLED AT a.js:14\nCONVERTED AT a.js:14 FROM member_id TO memberId\nREADS {read} needed AT a.js:10\n"
        )
    };
    let helpers = [
        "const toCamel = (input) => mapKeys(input, camelCase);",
        "function toCamel(input) { return mapKeys(input, camelCase); }",
        "import { toCamel } from \"keys\";",
    ];
    for helper in helpers {
        let good = run(helper, "args.memberId", &answer("memberId"));
        assert!(good.is_empty(), "{helper}: {good:?}");
        let bad = run(helper, "args.member_id", &answer("member_id"));
        assert!(is_for_a_person(&bad, "pause"), "{helper}: {bad:?}");
    }
}

#[test]
fn not_converted_does_not_settle_names_that_code_sees_going_through_a_call() {
    let found = |line: &str| {
        let source = app(line, "args.member_id").replace("args.cardNumber", "args.card_number");
        let answer = find("NOT CONVERTED").replace("cardNumber", "card_number")
            + &pause("NOT CONVERTED", "member_id");
        left(&[("a.js", &source)], &answer)
    };
    let open = found(LINE);
    // One line for the call, not one for each tool or field.
    assert_eq!(open.len(), 1, "{open:?}");
    for text in ["`find`", "`pause`", "`camelizeKeys`", "a.js:10"] {
        assert!(open[0].contains(text), "{text}: {open:?}");
    }
    // This call does not get the arguments.
    let source = app(
        "const args = input; const other = camelizeKeys(session);",
        "args.member_id",
    )
    .replace("args.cardNumber", "args.card_number")
    .replace("name === \"pause\"", "name === PAUSE");
    let answer = pause("NOT CONVERTED", "member_id");
    let person = left(&[("a.js", &source)], &answer);
    assert!(
        !person.iter().any(|line| line.contains("camelizeKeys")),
        "{person:?}"
    );
}
