//! `text(arguments, "berth")` in Python, and a model that left the field out.

use super::compare_ecma::compared;

/// How many differences are certain, how many are for a person, and how many are open.
type Told = (usize, usize, usize);

const CERTAIN: Told = (1, 0, 0);
const FOR_A_PERSON: Told = (0, 1, 0);
const NOTHING: Told = (0, 0, 0);

fn told(function: &str, needed: bool, code: &str) -> Told {
    let required = if needed { "\"berth\"" } else { "" };
    let code = code.replace('\n', "\n        ");
    let source = format!(
        r#"import anthropic
client = anthropic.Anthropic()

{function}

TOOLS = [
    {{"name": "read_berth", "description": "d", "input_schema": {{"type": "object", "properties": {{"kind": {{"type": "string"}}, "berth": {{"type": "string"}}}}, "required": [{required}]}}}},
    {{"name": "read_line", "description": "d", "input_schema": {{"type": "object", "properties": {{"line": {{"type": "string"}}}}, "required": ["line"]}}}},
]

def run(block):
    if block.name == "read_berth":
        {code}
    if block.name == "read_line":
        return load(line=take(block.input, "line"))
    raise ValueError("Unknown tool")

for block in client.messages.create(tools=TOOLS).content:
    if block.type == "tool_use":
        run(block)
"#
    );
    let found = compared(&[("a.py", &source)]);
    (
        found.differences.len(),
        found.held.len(),
        found.not_compared.len(),
    )
}

const GIVES_NOTHING: [&str; 3] = [
    "def take(a, k):\n    return a.get(k)",
    "def take(a, k):\n    v = a.get(k)\n    if isinstance(v, str) and v.strip():\n        return v.strip()\n    return None",
    "def take(a, k, must=False):\n    v = a.get(k)\n    if must and v is None:\n        raise ValueError(k)\n    return v",
];
const RAISES: [&str; 2] = [
    "def take(a, k):\n    v = a.get(k)\n    if not v:\n        raise ValueError(f\"{k} is required\")\n    return v",
    "def take(a, k):\n    if k not in a:\n        raise ValueError(k)\n    return a[k]",
];
const BREAKS: [&str; 2] = [
    "def take(a, k):\n    return a[k]",
    "def take(a, k):\n    return a.get(k).strip()",
];
const FILLS: [&str; 2] = [
    "def take(a, k):\n    return str(a.get(k) or \"\").strip()",
    "def take(a, k, other=\"quay\"):\n    return a.get(k, other)",
];

const GIVES_UP: &str = "berth = take(block.input, \"berth\")\nif not berth:\n    raise ValueError(\"berth is required\")\nreturn load(b=berth)";
const USES: &str = "return load(b=take(block.input, \"berth\").strip())";
const USES_BY_NAME: &str = "berth = take(block.input, \"berth\")\nreturn load(b=berth.strip())";
const COPES: &str =
    "berth = take(block.input, \"berth\")\nreturn load(b=berth) if berth else load()";
const CAUGHT: &str = "try:\n    berth = take(block.input, \"berth\").strip()\nexcept Exception:\n    berth = \"quay\"\nreturn load(b=berth)";

#[test]
fn what_the_function_gives_is_used_as_if_it_were_there() {
    for function in GIVES_NOTHING {
        assert_eq!(told(function, false, USES), CERTAIN, "{function}");
        assert_eq!(told(function, false, USES_BY_NAME), CERTAIN, "{function}");
        assert_eq!(told(function, false, GIVES_UP), FOR_A_PERSON, "{function}");
        assert_eq!(told(function, false, COPES), NOTHING, "{function}");
    }
}

#[test]
fn a_function_that_fails_without_it_says_so_for_its_caller() {
    for code in [USES, USES_BY_NAME, COPES] {
        for function in RAISES {
            assert_eq!(
                told(function, false, code),
                FOR_A_PERSON,
                "{function} {code}"
            );
        }
        for function in BREAKS {
            assert_eq!(told(function, false, code), CERTAIN, "{function} {code}");
        }
    }
}

#[test]
fn a_correct_place_is_left_alone() {
    let all = GIVES_NOTHING.into_iter().chain(RAISES).chain(BREAKS);
    for function in all.chain(FILLS) {
        for code in [GIVES_UP, USES, USES_BY_NAME, COPES, CAUGHT] {
            assert_eq!(told(function, true, code), NOTHING, "{function} {code}");
        }
        assert_eq!(told(function, false, CAUGHT), NOTHING, "{function}");
    }
    for function in FILLS {
        for code in [USES, USES_BY_NAME, COPES] {
            assert_eq!(told(function, false, code), NOTHING, "{function} {code}");
        }
    }
}

#[test]
fn it_counts_only_where_the_code_always_gets_there() {
    let one = "if block.input.get(\"kind\") == \"a\":\n    return load(b=take(block.input, \"berth\").strip())\nreturn load()";
    for function in GIVES_NOTHING.into_iter().chain(RAISES).chain(BREAKS) {
        assert_eq!(told(function, false, one), NOTHING, "{function}");
    }
}
