//! Code that picks a tool by a name nothing on the way calls one, arms of which only one runs, and
//! fields whose names are handed on from function to function.

use super::compare_ecma::{compared, lines};

/// Tools that agree, faults, and what nobody can tell.
fn told(file: &str, source: &str) -> (usize, usize, usize) {
    let found = compared(&[(file, source)]);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

const LOCAL: &str = "{ items: await builtIn(tool.function.name, args, extras) }";
const PY_LOCAL: &str = "built_in(tool.function.name, args, extras)";

const TS: &str = r#"import OpenAI from "openai";
enum Names { Ship = "find_ship", Berth = "drop_berth" }
const ship: any = { type: "function", readonly: true, preprocessArgs: async (args: any) => ({ x: args.harbour }), function: { name: Names.Ship, description: "b", parameters: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } } };
const berth: any = { type: "function", readonly: true, function: { name: Names.Berth, description: "b", parameters: { type: "object", properties: { ident: { type: "string" } }, required: ["ident"] } } };
export const all = [ship, berth];
function parsed(toolCall: any): Record<string, any> {
  const args = toolCall.function?.arguments;
  if (args && typeof args === "object" && !Array.isArray(args) && Object.keys(args).length > 0) { return args; }
  try { return JSON.parse(toolCall.function?.arguments?.trim() || "{}"); } catch (e) { return {}; }
}
export async function builtIn(functionName: string, args: any, extras: any) {
  switch (functionName) {
    case Names.Ship: return await findShip(args, extras);
    case Names.Berth: return await dropBerth(args, extras);
    default: throw new Error("not found");
  }
}
const findShip = async (args: any, extras: any) => extras.db.find(args.harbour.trim());
const dropBerth = async (args: any, extras: any) => extras.db.drop(args.FIELD.trim());
export async function callTool(tool: any, toolCall: any, extras: any) {
  try {
    const args = parsed(toolCall);
    const { items } = WAY;
    return items;
  } catch (e) { return []; }
}
"#;

const PY: &str = r#"import json
SHIP = {"type": "function", "function": {"name": "find_ship", "description": "b", "parameters": {"type": "object", "properties": {"harbour": {"type": "string"}, "limit": {"type": "integer"}}, "required": ["harbour"]}}}
BERTH = {"type": "function", "function": {"name": "drop_berth", "description": "b", "parameters": {"type": "object", "properties": {"ident": {"type": "string"}, "note": {"type": "string"}}, "required": ["ident"]}}}
ALL = [SHIP, BERTH]
def parsed(tool_call):
    raw = tool_call.function.arguments
    if isinstance(raw, dict):
        return raw
    try:
        return json.loads(tool_call.function.arguments or "{}")
    except ValueError:
        return {}
def text(args, key):
    if key not in args:
        raise ValueError(f"{key} is required")
    return args[key]
def maybe(args, key):
    if args.get(key) is None:
        return None
    return text(args, key)
def built_in(kind, args, extras):
    if kind == "find_ship":
        return extras.db.find(text(args, "harbour"), args.get("limit"))
    if kind == "drop_berth":
        return extras.db.drop(text(args, "FIELD"), maybe(args, "note"))
    raise ValueError(kind)
def call_tool(tool, tool_call, extras):
    args = parsed(tool_call)
    WAY
"#;

fn ts(field: &str, way: &str) -> (usize, usize, usize) {
    let way = way.replace("LOCAL", LOCAL);
    told("a.ts", &TS.replace("FIELD", field).replace("WAY", &way))
}

fn py(field: &str, way: &str) -> (usize, usize, usize) {
    let way = way.replace("LOCAL", PY_LOCAL);
    told("a.py", &PY.replace("FIELD", field).replace("WAY", &way))
}

#[test]
fn a_name_that_is_held_against_the_tools_is_one() {
    assert_eq!(ts("ident", "LOCAL"), (2, 0, 0));
    assert_eq!(ts("id", "LOCAL"), (1, 1, 0));
    assert_eq!(py("ident", "return LOCAL"), (2, 0, 0));
    assert_eq!(py("id", "return LOCAL"), (1, 1, 0));
    // Texts of which most are no tools are something else.
    let other = |source: &str, one: &str, more: &str| source.replace(one, &format!("{more}{one}"));
    let cases = "    case \"a\": return 1;\n    case \"b\": return 2;\n    case \"c\": return 3;\n";
    let source = other(TS, "    case Names.Ship:", cases);
    let source = source.replace("FIELD", "id").replace("WAY", LOCAL);
    assert_eq!(
        told(
            "a.ts",
            &source.replace("tool.function.name", "kindOf(tool)")
        )
        .1,
        0
    );
}

/// What the other arm does with the arguments changes nothing here, and may read what this one
/// does not.
#[test]
fn only_one_arm_runs() {
    for way in [
        "tool.uri ? await http(tool.uri, args, extras) : LOCAL",
        "!tool.uri ? LOCAL : await http(tool.uri, args, extras)",
        "tool.uri ? await client.callTool({ name: tool.function.name, arguments: args }) : LOCAL",
    ] {
        assert_eq!(ts("ident", way), (2, 0, 0), "{way}");
        assert_eq!(ts("id", way), (1, 1, 0), "{way}");
    }
    for way in [
        "if tool.uri:\n        return remote(tool.uri, args)\n    return LOCAL",
        "if tool.uri:\n        found = remote(tool.uri, args)\n    else:\n        found = LOCAL\n    return found",
        "return remote(tool.uri, args) if tool.uri else LOCAL",
        "if not tool.uri:\n        return LOCAL\n    return remote(tool.uri, args)",
    ] {
        assert_eq!(py("ident", way), (2, 0, 0), "{way}");
        assert_eq!(py("id", way), (1, 1, 0), "{way}");
    }
    // One that runs before may give the field.
    assert_eq!(ts("id", "(await filled(args), LOCAL)").1, 0);
    for way in [
        "if tool.uri:\n        filled(args)\n    return LOCAL",
        "filled(args)\n    return LOCAL",
    ] {
        assert_eq!(py("id", way).1, 0, "{way}");
    }
}

#[test]
fn a_field_only_the_other_arm_may_read_is_open() {
    let way = "tool.uri ? await http(tool.uri, args, extras) : LOCAL";
    let source = TS.replace("extras.db.drop(args.FIELD.trim())", "extras.db.drop()");
    let source = source.replace("WAY", &way.replace("LOCAL", LOCAL));
    let found = compared(&[("a.ts", &source)]);
    assert_eq!(found.differences.len(), 0);
    let said = lines(&found).join("\n");
    let open = &found.not_compared;
    assert_eq!(open.len(), 1, "{said}");
    assert!(open[0]
        .reason
        .contains("no code that was read takes `ident`"));
}

const HANDED_ON: &str = r#"import OpenAI from "openai";
const tools: any = [{ type: "function", function: { name: "find_ship", description: "b", parameters: { type: "object", properties: { harbour: { type: "string" }, limit: { type: "integer" } }, required: ["harbour"] } } },
 { type: "function", function: { name: "drop_berth", description: "b", parameters: { type: "object", properties: { ident: { type: "string" } , note: { type: "string" }}, required: ["ident"] } } }];
function text(args: any, key: string, empty = false): string {
  if (!args || !(key in args)) throw new Error(`${key} is required`);
  let value = args[key];
  if (typeof value === "object" && value !== null) {
    try { value = JSON.stringify(value); return value; } catch (e) {}
  }
  if (typeof value !== "string") throw new Error(`${key} is required`);
  return value;
}
function maybe(args: any, key: string, empty = false) {
  if (typeof args?.[key] === "undefined") return undefined;
  return text(args, key, empty);
}
export async function turn(messages: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const t of r.choices[0].message.tool_calls) {
    const args = JSON.parse(t.function.arguments);
    switch (t.function.name) {
      case "find_ship": messages.push(await db.find(text(args, "harbour"), args.limit ?? 5)); break;
      case "drop_berth": messages.push(await db.drop(text(args, "FIELD"), maybe(args, "note"))); break;
    }
  }
}
"#;

#[test]
fn a_name_that_is_handed_on() {
    let of = |field: &str| told("a.ts", &HANDED_ON.replace("FIELD", field));
    assert_eq!(of("ident"), (2, 0, 0));
    assert_eq!(of("id"), (1, 1, 0));
    // One name that the code does not show may be any.
    let hidden = HANDED_ON.replace("maybe(args, \"note\")", "maybe(args, keyOf(t))");
    assert_eq!(told("a.ts", &hidden.replace("FIELD", "id")).1, 0);
    // The same in Python, where `maybe` calls `text`.
    let hidden = PY.replace("maybe(args, \"note\")", "maybe(args, extras.key)");
    let hidden = hidden.replace("WAY", &format!("return {PY_LOCAL}"));
    assert_eq!(told("a.py", &hidden.replace("FIELD", "id")).1, 0);
}
