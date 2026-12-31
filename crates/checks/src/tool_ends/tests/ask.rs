//! The questions for a reviewer, and what an answer may change.

use super::ends;
use crate::tool_ends::ask::answer::parse;
use crate::tool_ends::ask::apply::{apply, Reviewed};
use crate::tool_ends::ask::{questions, Question};
use crate::tool_ends::compare::compare;

/// `find` is run and `refund` is open: the arguments of both go to a package.
const APP: &str = r#"
import Anthropic from "@anthropic-ai/sdk";
import { convert } from "keys";
const client = new Anthropic();
const tools = [
  { name: "find", input_schema: { type: "object", properties: { code: { type: "string" } }, required: ["code"] } },
  { name: "refund", input_schema: { type: "object", properties: { code: { type: "string" } }, required: ["code"] } },
];
const rights = { staff: ["find", "refund"] };
const labels = { find: "Find", refund: "Give money back" };
const handlers = {
  find: (args) => load(args.code),
  refund: giveBack,
};
function giveBack(args) {
  return pay(args.id.trim());
}
export async function turn(messages) {
  const reply = await client.messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type !== "tool_use") continue;
    console.log(block.name);
    await handlers[block.name](convert(block.input));
  }
}
"#;

const FIND: &str = "TOOL find\nPICKED AT src/agent.js:12\nCALLED AT src/agent.js:23\nNOT CONVERTED\nREADS code needed AT src/agent.js:12\n";

fn answered(text: &str) -> (Vec<Question>, Reviewed) {
    let files = [("src/agent.js".to_string(), APP.to_string())];
    let ends = ends(&[("src/agent.js", APP)]);
    let first = compare(&ends);
    let asked = questions(&ends, &first);
    let answers = asked.iter().map(|q| (q.clone(), parse(text))).collect();
    let answers: Vec<_> = answers;
    let reviewed = apply(&ends, &first, &files, &answers);
    (asked, reviewed)
}

#[test]
fn one_cause_is_one_question_with_every_tool_it_leaves_open() {
    let (asked, _) = answered("");
    assert_eq!(asked.len(), 1, "{asked:#?}");
    let ends = ends(&[("src/agent.js", APP)]);
    let text = asked[0].text(&ends);
    assert!(
        text.contains(
            "At: src/agent.js:23\nTools: `find` (src/agent.js:6), `refund` (src/agent.js:7)\n"
        ),
        "{text}"
    );
    // The fields the model is told about are known.
    assert!(!text.contains("TOLD"), "{text}");
}

#[test]
fn an_answer_is_compared_like_what_the_readers_found() {
    let refund = "TOOL refund\nPICKED AT src/agent.js:13\nCALLED AT src/agent.js:23\nNOT CONVERTED\nREADS id needed AT src/agent.js:16\n";
    let (_, found) = answered(&format!("{FIND}\n{refund}"));
    assert_eq!(found.refused, []);
    assert_eq!(found.compared.agree, 1);
    assert_eq!(
        found.compared.lines(),
        ["`refund` needs `id` in src/agent.js:16. Its description in src/agent.js:7 has no such field, but `code`, which the code does not read."]
    );
}

#[test]
fn a_tool_that_nothing_runs_goes_to_a_person() {
    let (_, found) = answered(&format!("{FIND}\nTOOL refund\nNOTHING RUNS IT\n"));
    assert_eq!(
        found.compared.lines(),
        ["Likely a fault, for a person to check: `refund` (src/agent.js:7): the reviewer found no code that runs it."]
    );
}

#[test]
fn an_answer_whose_lines_do_not_hold_leaves_the_tool_open() {
    for (picked, called, read) in [
        // A list of rights, a label, the description itself, a line without the name.
        (9, 23, 16),
        (10, 23, 16),
        (7, 23, 16),
        (23, 23, 16),
        // Nothing is called, only a log is written, another function is called.
        (13, 21, 16),
        (13, 22, 16),
        (13, 19, 16),
        // The field does not stand there, or stands in the description only.
        (13, 23, 23),
        (13, 23, 7),
        (13, 99, 16),
    ] {
        let refund = format!("TOOL refund\nPICKED AT src/agent.js:{picked}\nCALLED AT src/agent.js:{called}\nNOT CONVERTED\nREADS code needed AT src/agent.js:{read}\n");
        let refund = refund.replace(
            "READS code",
            if read == 7 { "READS code" } else { "READS id" },
        );
        let (_, found) = answered(&format!("{FIND}\n{refund}"));
        let case = format!("{picked} {called} {read}");
        assert_eq!(found.refused.len(), 1, "{case}: {found:#?}");
        assert!(found.compared.differences.is_empty(), "{case}");
        let lines = found.compared.lines();
        assert_eq!(lines.len(), 1, "{case}: {lines:#?}");
        assert!(lines[0].contains("`refund`"), "{case}: {lines:#?}");
    }
}

#[test]
fn a_tool_without_an_answer_stays_open() {
    for rest in [
        "",
        "TOOL refund\nCAN'T TELL the package is not here\n",
        "TOOL refund\nPICKED AT src/agent.js:13\n",
        "TOOL refund\nPICKED AT src/agent.js:13\nCALLED AT src/agent.js:23\nNOT CONVERTED\nREADS id AT nowhere\n",
        "TOOL other\nNOTHING RUNS IT\n",
    ] {
        let (_, found) = answered(&format!("{FIND}\n{rest}"));
        let lines = found.compared.lines();
        assert_eq!(lines.len(), 1, "{rest}: {lines:#?}");
        assert!(lines[0].starts_with("Can't tell") && lines[0].contains("`refund`"));
    }
}

#[test]
fn a_branch_belongs_to_the_name_it_asks_for() {
    let app = r#"
import anthropic
from keys import convert
client = anthropic.Anthropic()
TOOLS = [
    {"name": "find", "input_schema": {"type": "object", "properties": {"code": {"type": "string"}}}},
    {"name": "refund", "input_schema": {"type": "object", "properties": {"code": {"type": "string"}}}},
]
def turn(messages):
    reply = client.messages.create(model="m", tools=TOOLS, messages=messages)
    for block in reply.content:
        if block.type != "tool_use":
            continue
        args = convert(block.input)
        if block.name == "find":
            load(args["code"])
        elif block.name in ("refund", "void"):
            pay(args["code"])
"#;
    let files = [("agent.py".to_string(), app.to_string())];
    let ends = ends(&[("agent.py", app)]);
    let first = compare(&ends);
    let asked = questions(&ends, &first);
    let refused = |called: u32| {
        let text = format!("TOOL refund\nPICKED AT agent.py:17\nCALLED AT agent.py:{called}\nNOT CONVERTED\nREADS code needed AT agent.py:18\n");
        let answers: Vec<_> = asked.iter().map(|q| (q.clone(), parse(&text))).collect();
        apply(&ends, &first, &files, &answers).refused.len()
    };
    assert_eq!((refused(18), refused(16)), (0, 1));
}

#[test]
fn a_part_that_was_not_read_is_asked_about_and_its_tools_are_compared() {
    let app = r#"
from crewai.tools import tool
@tool
def find_order(code: str) -> str:
    return load(code)
AGENT = create_agent(tools=[find_order])
"#;
    let files = [("agent.py".to_string(), app.to_string())];
    let ends = ends(&[("agent.py", app)]);
    let first = compare(&ends);
    assert_eq!(first.not_read.len(), 1);
    let asked = questions(&ends, &first);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].text(&ends).contains("Find every tool"));
    let after = |text: &str| {
        let answers: Vec<_> = asked.iter().map(|q| (q.clone(), parse(text))).collect();
        apply(&ends, &first, &files, &answers).compared
    };
    let told =
        "TOOL find_order\nSENT AS find_order AT agent.py:4\nTOLD code required AT agent.py:4\n";
    let run = "PICKED AT agent.py:4\nCALLED AT agent.py:5\nNOT CONVERTED\nREADS code needed AT agent.py:5\n";
    let found = after(&format!("{told}{run}"));
    assert_eq!((found.agree, found.lines().len()), (1, 0), "{found:#?}");
    let found = after(&format!("{told}NOTHING RUNS IT\n"));
    assert_eq!(found.lines().len(), 1, "{found:#?}");
    assert!(found.lines()[0].starts_with("Likely a fault"));
    // No tool found is no answer.
    assert_eq!(after("There are none.").not_read, first.not_read);
}

#[test]
fn the_branch_for_every_other_name_shows_only_the_one_tool_that_is_left() {
    let app = |more: &str| {
        format!(
            r#"
import anthropic
client = anthropic.Anthropic()
TOOLS = [
    {{"name": "find", "input_schema": {{"type": "object", "properties": {{"code": {{"type": "string"}}}}, "required": ["code"]}}}},
    {{"name": "refund", "input_schema": {{"type": "object", "properties": {{"code": {{"type": "string"}}}}, "required": ["code"]}}}},
    {more}
]
def turn(messages):
    reply = client.messages.create(model="m", tools=TOOLS, messages=messages)
    for block in reply.content:
        if block.type == "tool_use":
            if block.name == "find":
                load(block.input["code"])
            else:
                pay(block.input["code"])
"#
        )
    };
    let answer = "PICKED AT agent.py:15\nCALLED AT agent.py:16\nNOT CONVERTED\nREADS code needed AT agent.py:16\n";
    let after = |more: &str| {
        let app = app(more);
        let files = [("agent.py".to_string(), app.clone())];
        let ends = ends(&[("agent.py", &app)]);
        let first = compare(&ends);
        let text = format!("TOOL refund\n{answer}\nTOOL void\n{answer}");
        let asked = questions(&ends, &first).into_iter();
        let answers: Vec<_> = asked.map(|q| (q, parse(&text))).collect();
        apply(&ends, &first, &files, &answers)
            .compared
            .lines()
            .len()
    };
    assert_eq!(after(""), 0);
    // The branch of one of the two was forgotten.
    let more = r#"{"name": "void", "input_schema": {"type": "object", "properties": {"code": {"type": "string"}}, "required": ["code"]}},"#;
    assert_eq!(after(more), 2);
}

/// What is left of `files` when every question gets the same answer.
pub(super) fn left(files: &[(&str, &str)], answer: &str) -> Vec<String> {
    let ends = ends(files);
    let first = compare(&ends);
    let asked = questions(&ends, &first);
    assert!(!asked.is_empty(), "{:?}", first.lines());
    let answers: Vec<_> = asked.into_iter().map(|q| (q, parse(answer))).collect();
    let owned: Vec<(String, String)> = files
        .iter()
        .map(|(path, source)| ((*path).to_string(), (*source).to_string()))
        .collect();
    apply(&ends, &first, &owned, &answers).compared.lines()
}

#[test]
fn a_line_that_only_says_which_fields_are_allowed_reads_none() {
    let python = r#"
from anthropic import Anthropic
from pydantic import BaseModel
client = Anthropic()
class ListEvents(BaseModel):
    day: str
MODELS = {"list_events": ListEvents}
TOOLS = [{"name": "list_events", "input_schema": {"type": "object", "properties": {"day": {"type": "string"}}, "required": ["day"]}}]
def run(name, raw):
    data = MODELS[name](**raw)
    if name == "list_events":
        return events(data.date)
def answer(messages):
    reply = client.messages.create(model="m", tools=TOOLS, messages=messages)
    return [run(b.name, b.input) for b in reply.content if b.type == "tool_use"]
"#;
    let answer = |line| {
        format!("TOOL list_events\nPICKED AT agent.py:11\nCALLED AT agent.py:12\nNOT CONVERTED\nREADS {line}\n")
    };
    let files = [("agent.py", python)];
    let kept = left(&files, &answer("day needed AT agent.py:6"));
    assert!(kept[0].starts_with("Can't tell"), "{kept:?}");
    let found = left(&files, &answer("date needed AT agent.py:12"));
    assert!(
        found[0].starts_with("`list_events` needs `date`"),
        "{found:?}"
    );

    let ecma = r#"
import Anthropic from "@anthropic-ai/sdk";
import { z } from "zod";
import { check } from "schema-checks";
const client = new Anthropic();
const models = {
  list_events: z.object({
    day: z.string(),
  }),
};
const tools = [{ name: "list_events", input_schema: { type: "object", properties: { day: { type: "string" } }, required: ["day"] } }];
export async function answer(messages) {
  const reply = await client.messages.create({ model: "m", messages, tools });
  for (const block of reply.content) {
    if (block.type !== "tool_use") continue;
    const data = check(models[block.name], block.input);
    if (block.name === "list_events") await events(data.date);
  }
}
"#;
    let files = [("agent.ts", ecma)];
    let answer = "TOOL list_events\nPICKED AT agent.ts:17\nCALLED AT agent.ts:17\nNOT CONVERTED\nREADS day needed AT agent.ts:8\n";
    let kept = left(&files, answer);
    assert!(kept[0].starts_with("Can't tell"), "{kept:?}");
}

#[test]
fn an_object_made_in_the_table_is_the_code_of_its_tool() {
    let source = r#"
import OpenAI from "openai";
const client = new OpenAI();
class GetOrder { run(args) { return load(args.code); } }
const p = (properties) => ({ type: "object", properties, required: Object.keys(properties) });
const tools = [{ type: "function", name: "get_order", parameters: p({ id: { type: "string" } }) }];
const byName = { get_order: new GetOrder() };
export async function answer(input) {
  const reply = await client.responses.create({ model: "m", input, tools });
  for (const item of reply.output) if (item.type === "function_call") await byName[item.name].run(JSON.parse(item.arguments));
}
"#;
    let answer = "TOOL get_order\nSENT AS get_order AT agent.js:6\nTOLD id required AT agent.js:6\nPICKED AT agent.js:7\nCALLED AT agent.js:10\nNOT CONVERTED\nREADS code needed AT agent.js:4\n";
    let found = left(&[("agent.js", source)], answer);
    assert!(
        found[0].starts_with("`get_order` needs `code`"),
        "{found:?}"
    );
}

#[test]
fn a_field_that_only_the_answer_calls_needed_goes_to_a_person() {
    let source = r#"
import Anthropic from "@anthropic-ai/sdk";
import defaults from "./defaults.json";
const client = new Anthropic();
const tools = [{ name: "search", input_schema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } }];
function run(name, args) {
  for (const [key, value] of Object.entries(defaults[name])) args[key] ??= value;
  switch (name) {
    case "search": return find(args.text, args.limit);
  }
}
export async function answer(messages) {
  const reply = await client.messages.create({ model: "m", messages, tools });
  for (const block of reply.content) if (block.type === "tool_use") run(block.name, block.input);
}
"#;
    let files = [("agent.js", source)];
    let picked = "TOOL search\nPICKED AT agent.js:9\nCALLED AT agent.js:9\nNOT CONVERTED\n";
    // The app may fill `limit` in itself: no line shows that it does not.
    let answer =
        format!("{picked}READS text needed AT agent.js:9\nREADS limit needed AT agent.js:9");
    let person = left(&files, &answer);
    assert_eq!(person.len(), 1);
    assert!(
        person[0].starts_with("Likely a fault, for a person"),
        "{person:?}"
    );
    assert!(person[0].contains("`limit`"), "{person:?}");
    // Here the described `text` is left over too: the two ends have different names for it.
    let both = left(&files, &format!("{picked}READS limit needed AT agent.js:9"));
    assert!(both[0].starts_with("`search` needs `limit`"), "{both:?}");
}
