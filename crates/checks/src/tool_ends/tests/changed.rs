//! What becomes of a description after it was written. Any change to its fields, and any use that
//! is not understood, leaves them open; what only reads it or passes it on does not.

use super::compare_ecma::compared;
use crate::tool_ends::compare::Compared;

/// The tool gets `reason` from nowhere but `more`, which stands between the tools and the call.
fn ecma(more: &str, given: &str) -> Compared {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
import Ajv from "ajv";
import {{ KEY, R, S, more, patch, patchAll, addReason, withReason, withReasons, schemaOf }} from "./more.js";
const client = new Anthropic();
const tools = [
  {{ name: "find_order", description: "Find", input_schema: {{ type: "object", properties: {{ code: {{ type: "string" }} }}, required: ["code"] }} }},
];
{more}
export async function turn(messages) {{
  const reply = await client.messages.create({{ model: "m", max_tokens: 500, tools: {given}, messages }});
  for (const block of reply.content) {{
    if (block.type === "tool_use" && block.name === "find_order") await findOrder(block.input.code, block.input.reason.trim());
  }}
}}
"#
    );
    compared(&[("src/agent.js", &source), ("src/more.js", MORE_JS)])
}

/// What the apps put into a description. A field that code adds has its name there.
const MORE_JS: &str = r#"
export const KEY = "reason";
export const R = { type: "string" };
export const S = { type: "object", properties: { code: R, reason: R }, required: ["code", "reason"] };
export const more = { input_schema: S };
export const schemaOf = () => S;
export const withReason = (what) => Object.assign(what, more);
export const addReason = (tool) => ({ ...tool, ...more });
export const withReasons = (tools) => tools.map(addReason);
export const patch = (schema) => { schema.properties.reason = R; };
export const patchAll = (tools) => { for (const one of tools) patch(one.input_schema); };
"#;
const MORE_PY: &str = r#"
KEY = "reason"
R = {"type": "string"}
S = {"type": "object", "properties": {"code": R, "reason": R}, "required": ["code", "reason"]}
more = {"input_schema": S}
def schema_of(tool):
    return S
def with_reason(what):
    return {**what, **more}
def add_reason(tool):
    return {**tool, **more}
def with_reasons(tools):
    return [add_reason(one) for one in tools]
def patch(schema):
    schema["properties"]["reason"] = R
def patch_all(tools):
    for one in tools:
        patch(one["input_schema"])
"#;

fn python(more: &str, given: &str) -> Compared {
    let source = format!(
        r#"
import copy, json, jsonschema
import anthropic
from more import KEY, R, S, more, patch, patch_all, add_reason, with_reason, with_reasons, schema_of
client = anthropic.Anthropic()
TOOLS = [
    {{"name": "find_order", "description": "Find", "input_schema": {{"type": "object", "properties": {{"code": {{"type": "string"}}}}, "required": ["code"]}}}},
]
{more}
def turn(messages):
    reply = client.messages.create(model="m", max_tokens=500, tools={given}, messages=messages)
    for block in reply.content:
        if block.type == "tool_use" and block.name == "find_order":
            find_order(block.input["code"], block.input["reason"].strip())
"#
    );
    compared(&[("agent.py", &source), ("more.py", MORE_PY)])
}

/// The field that the code adds is seen, so both ends agree, or the tool stays open.
#[track_caller]
fn open(found: &Compared, case: &str) {
    assert!(found.differences.is_empty(), "{case}: {:#?}", found.lines());
    let says = |l: &String| l.starts_with("Can't tell") && l.contains("`find_order`");
    assert!(
        found.agree == 1 || found.lines().iter().any(says),
        "{case}: {:#?}",
        found.lines()
    );
}

#[track_caller]
fn certain(found: &Compared, case: &str) {
    assert_eq!(found.differences.len(), 1, "{case}: {:#?}", found.lines());
}

#[test]
fn a_changed_description_opens_its_fields() {
    for more in [
        "for (const t of tools) t.input_schema.properties.reason = R;",
        "for (const t of tools) { const { input_schema } = t; input_schema.properties[KEY] = R; }",
        "for (const { input_schema: { properties } } of tools) properties.reason = R;",
        "for (const t of tools) { const p = t.input_schema.properties; p.reason = R; }",
        "for (let i = 0; i < tools.length; i++) tools[i].input_schema.properties.reason = R;",
        "for (const t of tools) Object.assign(t.input_schema.properties, { reason: R });",
        "for (const t of tools) t.input_schema = withReason(t.input_schema);",
        "for (const t of tools) delete t.input_schema.properties.code;",
        "for (const t of tools) t.input_schema.required.push(\"reason\");",
        "tools.forEach(add); function add(t) { t.input_schema.properties.reason = R; }",
        "tools.find((t) => t.name === \"find_order\").input_schema.properties.reason = R;",
        "extend(tools); function extend(list) { for (const t of list) t.input_schema.properties.reason = R; }",
        "patchAll(tools);",
        "for (const t of tools) patch(t.input_schema);",
    ] {
        open(&ecma(more, "tools"), more);
    }
    for given in [
        "tools.map((t) => ({ ...t, input_schema: { ...t.input_schema, properties: { ...t.input_schema.properties, reason: R } } }))",
        "tools.map((t) => ({ ...t, input_schema: schemaOf(t) }))",
        "tools.map((t) => ({ ...t, ...more }))",
        "tools.map((t) => Object.assign({}, t, { input_schema: S }))",
        "tools.map(addReason)",
        "withReasons(tools)",
        "[...tools.map((t) => { const c = structuredClone(t); c.input_schema.properties.reason = R; return c; })]",
    ] {
        open(&ecma("", given), given);
    }
}

#[test]
fn a_description_that_is_only_read_or_passed_on_stays_certain() {
    for (more, given) in [
        ("", "tools"),
        ("console.log(tools.length, tools.map((t) => t.name).join());", "tools"),
        ("const names = new Set(tools.map((t) => t.name));", "[...tools]"),
        ("tools[tools.length - 1].cache_control = { type: \"ephemeral\" };", "tools"),
        ("", "tools.filter((t) => allowed.includes(t.name))"),
        ("const all = () => tools;", "all()"),
        ("", "tools.map((t) => ({ ...t, cache_control: { type: \"ephemeral\" } }))"),
        ("", "tools.map((t) => ({ name: t.name, description: t.description, input_schema: t.input_schema }))"),
        ("", "tools.map(({ name, description, input_schema }) => ({ name, description, input_schema }))"),
        ("for (const t of tools) for (const key of t.input_schema.required) check(key);", "tools"),
        ("for (const t of tools) if (!t.input_schema.properties) throw new Error(t.name);", "tools"),
        ("const request = { ...options, tools }; await client.messages.create(request);", "tools"),
        ("for (const t of tools) console.log({ ...call, tool: t });", "tools"),
    ] {
        certain(&ecma(more, given), &format!("{more} {given}"));
    }
}

#[test]
fn a_changed_description_opens_its_fields_in_python() {
    for more in [
        "for t in TOOLS:\n    t[\"input_schema\"][\"properties\"][\"reason\"] = R",
        "for t in TOOLS:\n    p = t[\"input_schema\"][\"properties\"]\n    p[KEY] = R",
        "for i, t in enumerate(TOOLS):\n    t[\"input_schema\"][\"properties\"].update(reason=R)",
        "for i in range(len(TOOLS)):\n    TOOLS[i][\"input_schema\"][\"properties\"][\"reason\"] = R",
        "for t in TOOLS:\n    t[\"input_schema\"][\"properties\"] |= {\"reason\": R}",
        "for t in TOOLS:\n    t[\"input_schema\"] = with_reason(t[\"input_schema\"])",
        "for t in TOOLS:\n    t.update(input_schema=S)",
        "for t in TOOLS:\n    del t[\"input_schema\"][\"properties\"][\"code\"]",
        "for t in TOOLS:\n    t[\"input_schema\"][\"required\"].append(\"reason\")",
        "for t in TOOLS:\n    t[\"input_schema\"].setdefault(\"required\", []).append(\"reason\")",
        "def extend(tools):\n    for t in tools:\n        t[\"input_schema\"][\"properties\"][\"reason\"] = R\nextend(TOOLS)",
        "patch_all(TOOLS)",
        "for t in TOOLS:\n    patch(t[\"input_schema\"])",
    ] {
        open(&python(more, "TOOLS"), more);
    }
    for given in [
        "[{**t, \"input_schema\": {**t[\"input_schema\"], \"properties\": {**t[\"input_schema\"][\"properties\"], \"reason\": R}}} for t in TOOLS]",
        "[{**t, \"input_schema\": schema_of(t)} for t in TOOLS]",
        "[{**t, **more} for t in TOOLS]",
        "[t | {\"input_schema\": S} for t in TOOLS]",
        "[dict(t, input_schema=S) for t in TOOLS]",
        "list(map(add_reason, TOOLS))",
        "with_reasons(TOOLS)",
    ] {
        open(&python("", given), given);
    }
}

#[test]
fn a_description_that_is_only_read_or_passed_on_stays_certain_in_python() {
    for (more, given) in [
        ("", "TOOLS"),
        ("print(len(TOOLS), [t[\"name\"] for t in TOOLS])", "TOOLS"),
        ("NAMES = {t[\"name\"] for t in TOOLS}", "list(TOOLS)"),
        ("TOOLS[-1][\"cache_control\"] = {\"type\": \"ephemeral\"}", "TOOLS"),
        ("", "[t for t in TOOLS if t[\"name\"] in allowed]"),
        ("def tools():\n    return copy.deepcopy(TOOLS)", "tools()"),
        ("", "[{**t, \"cache_control\": {\"type\": \"ephemeral\"}} for t in TOOLS]"),
        ("", "[{\"name\": t[\"name\"], \"description\": t[\"description\"], \"input_schema\": t[\"input_schema\"]} for t in TOOLS]"),
        ("for t in TOOLS:\n    for key in t[\"input_schema\"][\"required\"]:\n        check(key)", "TOOLS"),
        ("for t in TOOLS:\n    if not t[\"input_schema\"].get(\"properties\"):\n        raise ValueError(t[\"name\"])", "TOOLS"),
        ("request = {**options, \"tools\": TOOLS}\nclient.messages.create(**request)", "TOOLS"),
    ] {
        certain(&python(more, given), &format!("{more} {given}"));
    }
}

/// A new name leaves open which code runs the tool. New fields do not.
#[test]
fn a_new_name_leaves_open_what_runs_the_tool() {
    let app = |given: &str| {
        let source = format!(
            r#"
import Anthropic from "@anthropic-ai/sdk";
const client = new Anthropic();
const tools = [
  {{ name: "find", input_schema: {{ type: "object", properties: {{ code: {{ type: "string" }} }} }} }},
  {{ name: "refund", input_schema: {{ type: "object", properties: {{ code: {{ type: "string" }} }} }} }},
];
export async function turn(messages) {{
  const reply = await client.messages.create({{ model: "m", tools: {given}, messages }});
  for (const block of reply.content) {{
    if (block.type !== "tool_use") continue;
    if (block.name === "find") await find(block.input.code);
    else if (block.name === "shop_refund") await refund(block.input.code);
  }}
}}
"#
        );
        compared(&[("src/agent.js", &source)]).differences.len()
    };
    assert_eq!(app("tools"), 1);
    assert_eq!(
        app("tools.map((t) => ({ ...t, input_schema: more(t.input_schema) }))"),
        1
    );
    assert_eq!(
        app("tools.map((t) => ({ ...t, name: `shop_${t.name}` }))"),
        0
    );
}
