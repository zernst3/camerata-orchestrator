//! Fields that are read by a name which stands elsewhere, and code that goes over the whole of the
//! arguments without a name.

use super::compare_ecma::{compared, lines};

/// What is told, how many tools agree and how many are left open.
fn told(source: &str) -> (Vec<String>, usize, usize) {
    let found = compared(&[("a.ts", source)]);
    (lines(&found), found.agree, found.not_compared.len())
}

const SOURCE: &str = r#"import OpenAI from "openai";
const tools = [
  { type: "function", function: { name: "note", description: "a", parameters: { type: "object", properties: { title: { type: "string" }, body: { type: "string" } }, required: ["title"] } } },
  { type: "function", function: { name: "find", description: "b", parameters: { type: "object", properties: { words: { type: "string" } }, required: ["words"] } } },
];
function text(args: Record<string, unknown>, key: string): string {
  const v = args[key];
  if (typeof v !== "string") throw new Error(`${key} is required`);
  return v;
}
function maybe(args: Record<string, unknown>, key = "body") {
  return args[key];
}
function run(name: string, args: Record<string, unknown>) {
  switch (name) {
    case "note": return save(text(args, "title"), maybe(args));
    case "find": return search(text(args, "words"));
    default: throw new Error("unknown tool");
  }
}
export async function turn(messages) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools, messages });
  for (const call of reply.choices[0].message.tool_calls) {
    out.push(run(call.function.name, READ));
  }
}
"#;

const PARSED: &str = "JSON.parse(call.function.arguments)";

fn with(from: &str, to: &str) -> (Vec<String>, usize, usize) {
    let source = SOURCE.replace("READ", PARSED);
    assert!(source.contains(from), "{from}");
    told(&source.replace(from, to))
}

#[test]
fn a_helper_that_gets_the_name_of_the_field_reads_it() {
    assert_eq!(told(&SOURCE.replace("READ", PARSED)), (vec![], 2, 0));
}

#[test]
fn a_wrong_name_given_to_the_helper_is_a_fault_at_the_call() {
    let (found, agree, open) = with("text(args, \"words\")", "text(args, \"query\")");
    assert_eq!((found.len(), agree, open), (1, 1, 0), "{found:?}");
    assert!(
        found[0].contains("find needs query [words] a.ts:4 a.ts:17"),
        "{found:?}"
    );
    let (found, agree, open) = with("key = \"body\"", "key = \"text\"");
    assert_eq!((found.len(), agree, open), (1, 1, 0), "{found:?}");
}

#[test]
fn a_name_that_is_not_shown_stays_open() {
    let (found, _, open) = with("text(args, \"words\")", "text(args, wanted())");
    assert!(found.is_empty(), "{found:?}");
    assert!(open > 0);
}

#[test]
fn a_constant_names_the_field() {
    let from = "function maybe(";
    for (value, reports) in [("words", 0), ("query", 1)] {
        let to = format!("const FIELD = \"{value}\";\nfunction maybe(");
        let source = SOURCE.replace("READ", PARSED).replace(from, &to);
        let source = source.replace("text(args, \"words\")", "args[FIELD].trim()");
        let (found, agree, open) = told(&source);
        assert_eq!(
            (found.len(), agree, open),
            (reports, 2 - reports, 0),
            "{found:?}"
        );
    }
}

#[test]
fn a_loop_over_names_reads_each() {
    let each = "{ const out = {}; for (const key of [\"words\"]) { out[key] = args[key]; } return search(out); }";
    assert_eq!(
        with("return search(text(args, \"words\"));", each),
        (vec![], 2, 0)
    );
    let (found, _, open) = with(
        "return search(text(args, \"words\"));",
        &each.replace("[\"words\"]", "wanted()"),
    );
    assert!(found.is_empty() && open > 0, "{found:?}");
    let all = "{ [\"words\"].forEach((key) => use(args[key])); return 1; }";
    assert_eq!(
        with("return search(text(args, \"words\"));", all),
        (vec![], 2, 0)
    );
}

#[test]
fn a_text_that_is_mended_before_it_is_read_names_no_field() {
    let raw = "JSON.parse(call.function.arguments.trim().replace(/^```json/, \"\"))";
    assert_eq!(told(&SOURCE.replace("READ", raw)), (vec![], 2, 0));
    // Code that takes a field out of the text by its name may be the one that reads `words`.
    let wrong = SOURCE
        .replace("READ", PARSED)
        .replace("args, \"words\"", "args, \"text\"");
    assert_eq!(told(&wrong).0.len(), 1);
    for (pattern, certain) in [("/\"words\": \"(.*)\"/", 0), ("/\\{.*\\}/", 1)] {
        let more = format!("    keep(call.function.arguments.match({pattern}));\n    out.push");
        let (found, _, open) = told(&wrong.replace("    out.push", &more));
        assert_eq!(
            (found.len(), open),
            (certain, 1 - certain),
            "{pattern}: {found:?}"
        );
    }
}

#[test]
fn going_over_all_of_them_reads_none_by_name() {
    let walks = r#"function clean(value) {
  if (typeof value === "string") return SECRET.test(value.trim()) ? "***" : value;
  if (Array.isArray(value)) return value.map(clean);
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, clean(v)]));
  return value;
}
function run(name: string, args: Record<string, unknown>) {
  console.log(clean(args));
  if (Object.keys(args).some((key) => key.includes("path"))) audit(name);
"#;
    let from = "function run(name: string, args: Record<string, unknown>) {\n";
    assert_eq!(with(from, walks), (vec![], 2, 0));
    // So a wrong name is no less certain, unless all of them go where nobody sees.
    let wrong = SOURCE
        .replace("READ", PARSED)
        .replace("args, \"words\"", "args, \"text\"")
        .replace(from, walks);
    let (found, agree, open) = told(&wrong);
    assert_eq!((found.len(), agree, open), (1, 1, 0), "{found:?}");
    for to in [
        "return post(Object.entries(args).map(([k, v]) => `${k}=${v}`).join(\"&\"));",
        "Object.entries(args).forEach(([k, v]) => url.set(k, v));",
        "for (const [k, v] of Object.entries(args)) url.set(k, v);",
    ] {
        let (found, _, open) = told(&wrong.replace("console.log(clean(args));", to));
        assert!(found.is_empty() && open > 0, "{to}: {found:?}");
    }
}

const PYTHON: &str = r#"import json, re
from openai import OpenAI
TOOLS = [{"type": "function", "function": {"name": "drop", "description": "b", "parameters": {"type": "object", "properties": {"ident": {"type": "string"}}, "required": ["ident"]}}}]
BLOCK = re.compile(r"```json(.*)```", re.S)
def parse(raw):
    try:
        return json.loads(raw.strip())
    except json.JSONDecodeError:
        found = re.search(r"\{.*\}", raw, re.S)
        return json.loads(found.group(0)) if found else {}
def turn(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message
    for call in message.tool_calls:
        args = parse(call.function.arguments)
        if any("path" in key for key in args):
            audit(call.function.name)
        if call.function.name == "drop":
            drop(args["ident"].strip())
"#;

#[test]
fn a_text_that_is_mended_is_followed_in_python() {
    let of = |source: &str| {
        let found = compared(&[("a.py", source)]);
        (
            found.differences.len(),
            found.agree,
            found.not_compared.len(),
        )
    };
    assert_eq!(of(PYTHON), (0, 1, 0));
    assert_eq!(
        of(&PYTHON.replace("args[\"ident\"]", "args[\"id\"]")),
        (1, 0, 0)
    );
    for (from, to) in [
        ("re.search(r\"\\{.*\\}\", raw, re.S)", "BLOCK.search(raw)"),
        ("raw.strip()", "raw[raw.find(\"{\"):]"),
        ("raw.strip()", "re.sub(r\"^```json\", \"\", raw)"),
    ] {
        let other = PYTHON.replace(from, to);
        assert_ne!(other, PYTHON, "{from}");
        assert_eq!(of(&other), (0, 1, 0), "{to}");
    }
    // It takes a field out of the text by its name.
    let named = PYTHON
        .replace("r\"\\{.*\\}\"", "r'\"ident\": \"(.*)\"'")
        .replace("args[\"ident\"]", "args[\"id\"]");
    assert_eq!(of(&named), (0, 0, 1));
}
