//! Several tools share a function, and it gives up when a field is missing.

use super::compare_ecma::compared;

/// How many differences are certain, how many are for a person, and how many are open.
type Told = (usize, usize, usize);

const NOTHING: Told = (0, 0, 0);
const FOR_A_PERSON: Told = (0, 1, 0);

fn ecma(needed: bool, helper: &str, call: &str) -> Told {
    let needed = if needed { "\"berth\"" } else { "" };
    let cases = r#"case "show_berth": show(input); break;
        case "book_berth": book(input); break;"#;
    ecma_with(cases, needed, helper, call)
}

fn ecma_with(cases: &str, needed: &str, helper: &str, call: &str) -> Told {
    let source = format!(
        r#"import OpenAI from "openai";
const client = new OpenAI();
const TOOLS = [
  {{ type: "function", function: {{ name: "show_berth", description: "d", parameters: {{ type: "object", properties: {{ berth: {{ type: "string" }}, kind: {{ type: "string" }} }}, required: ["berth"] }} }} }},
  {{ type: "function", function: {{ name: "book_berth", description: "d", parameters: {{ type: "object", properties: {{ berth: {{ type: "string" }}, kind: {{ type: "string" }} }}, required: [{needed}] }} }} }},
];
function text(input: any, key: string) {{ const v = input[key]; if (typeof v !== "string") throw new Error(`${{key}} is required`); return v.trim(); }}
{helper}
function show(input: any) {{ return print(known(input), input.kind); }}
function book(input: any) {{ {call} }}
export async function turn(messages) {{
  const answer = await client.chat.completions.create({{ model: "m", tools: TOOLS, messages }});
  for (const call of answer.choices[0].message.tool_calls) {{
    const input = JSON.parse(call.function.arguments);
    try {{
      switch (call.function.name) {{
        {cases}
        default: throw new Error("Unknown tool: " + call.function.name);
      }}
    }} catch (error) {{ answers.push(String(error)); }}
  }}
}}
"#
    );
    let found = compared(&[("a.ts", &source)]);
    let (certain, held) = (found.differences.len(), found.held.len());
    (certain, held, found.not_compared.len())
}

const BOOK: &str = "return reserve(known(input), input.kind);";

#[test]
fn a_shared_function_that_gives_up_without_the_field_counts() {
    for helper in [
        "function known(input) { const id = text(input, \"berth\"); return find(id); }",
        "function known(input) { const id = input.berth; if (!id) throw new Error(\"berth is required\"); return find(id); }",
        "function known(input) { if (!input) throw new Error(\"nothing\"); if (typeof input.berth !== \"string\") throw new Error(\"berth is required\"); return find(input.berth); }",
    ] {
        assert_eq!(ecma(true, helper, BOOK), NOTHING, "{helper}");
        assert_eq!(ecma(false, helper, BOOK), FOR_A_PERSON, "{helper}");
    }
}

#[test]
fn what_a_shared_function_asks_at_times_is_no_fault() {
    for helper in [
        "function known(input) { if (strict) { return find(text(input, \"berth\")); } return first(); }",
        "function known(input) { if (!strict) return first(); return find(text(input, \"berth\")); }",
        "function known(input) { return strict && find(text(input, \"berth\")); }",
        "function known(input) { try { return find(text(input, \"berth\")); } catch { return first(); } }",
        "function known(input) { const id = input.berth ?? \"quay\"; return find(id); }",
        "function known(input) { const id = input.berth; return id ? find(id) : first(); }",
    ] {
        assert_eq!(ecma(false, helper, BOOK), NOTHING, "{helper}");
    }
    // The tool only runs it at times.
    let helper = "function known(input) { return find(text(input, \"berth\")); }";
    for call in [
        "return strict ? reserve(known(input), input.kind) : any();",
        "if (!strict) return any(); return reserve(known(input), input.kind);",
        "if (!input.berth) return any(); return reserve(known(input), input.kind);",
    ] {
        assert_eq!(ecma(false, helper, call), NOTHING, "{call}");
    }
}

fn python(needed: bool, helper: &str, call: &str) -> Told {
    let needed = if needed { "\"berth\"" } else { "" };
    let source = format!(
        r#"import json
from openai import OpenAI

client = OpenAI()
TOOLS = [
    {{"type": "function", "function": {{"name": "show_berth", "description": "d", "parameters": {{"type": "object", "properties": {{"berth": {{"type": "string"}}, "kind": {{"type": "string"}}}}, "required": ["berth"]}}}}}},
    {{"type": "function", "function": {{"name": "book_berth", "description": "d", "parameters": {{"type": "object", "properties": {{"berth": {{"type": "string"}}, "kind": {{"type": "string"}}}}, "required": [{needed}]}}}}}},
]


def text(data, key):
    value = data.get(key)
    if not value:
        raise ValueError(f"{{key}} is required")
    return value


{helper}


def show(data):
    return draw(known(data), data.get("kind"))


def book(data):
    {call}


def turn(messages):
    answer = client.chat.completions.create(model="m", tools=TOOLS, messages=messages)
    for call in answer.choices[0].message.tool_calls:
        data = json.loads(call.function.arguments)
        try:
            if call.function.name == "show_berth":
                show(data)
            elif call.function.name == "book_berth":
                book(data)
            else:
                raise ValueError("Unknown tool: " + call.function.name)
        except ValueError as error:
            answers.append(str(error))
"#
    );
    let found = compared(&[("a.py", &source)]);
    let (certain, held) = (found.differences.len(), found.held.len());
    (certain, held, found.not_compared.len())
}

/// Each `case` has its own way out, which is none for the next.
#[test]
fn the_way_out_of_another_case_is_no_question() {
    let cases = r#"case "show_berth": return show(input);
        case "book_berth": return book(input);"#;
    let helper = "function known(input) { return find(text(input, \"berth\")); }";
    assert_eq!(ecma_with(cases, "", helper, BOOK), FOR_A_PERSON);
    assert_eq!(ecma_with(cases, "\"berth\"", helper, BOOK), NOTHING);
}

const PYTHON_BOOK: &str = "return reserve(known(data), data.get(\"kind\"))";

#[test]
fn a_shared_function_that_gives_up_counts_in_python() {
    for helper in [
        "def known(data):\n    return find(text(data, \"berth\"))",
        "def known(data):\n    berth = data.get(\"berth\")\n    if not berth:\n        raise ValueError(\"berth is required\")\n    return find(berth)",
        "def known(data):\n    if \"berth\" not in data:\n        raise ValueError(\"berth is required\")\n    return find(data[\"berth\"])",
    ] {
        assert_eq!(python(true, helper, PYTHON_BOOK), NOTHING, "{helper}");
        assert_eq!(python(false, helper, PYTHON_BOOK), FOR_A_PERSON, "{helper}");
    }
}

#[test]
fn what_it_asks_at_times_is_no_fault_in_python() {
    for helper in [
        "def known(data):\n    if strict:\n        return find(text(data, \"berth\"))\n    return first()",
        "def known(data):\n    if not strict:\n        return first()\n    return find(text(data, \"berth\"))",
        "def known(data):\n    return strict and find(text(data, \"berth\"))",
        "def known(data):\n    return find(text(data, \"berth\")) if strict else first()",
        "def known(data):\n    try:\n        return find(text(data, \"berth\"))\n    except ValueError:\n        return first()",
        "def known(data):\n    return find(data.get(\"berth\", \"quay\"))",
    ] {
        assert_eq!(python(false, helper, PYTHON_BOOK), NOTHING, "{helper}");
    }
    let helper = "def known(data):\n    return find(text(data, \"berth\"))";
    for call in [
        "return reserve(known(data)) if strict else any(data.get(\"kind\"))",
        "if not data.get(\"berth\"):\n        return any(data.get(\"kind\"))\n    return reserve(known(data), data.get(\"kind\"))",
    ] {
        assert_eq!(python(false, helper, call), NOTHING, "{call}");
    }
}
