//! Code that first collects the names that are missing and then gives up.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn typescript(code: &str) -> Compared {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
const REQUIRED = ["id", "note"] as const;
export const save = tool({{ description: "s", inputSchema: z.object({{ id: z.string(), note: z.string().optional() }}), execute: async (args) => {{
  {code}
  return db.save({{ id: args.id, note: args.note }});
}} }});
"#
    );
    compared(&[("src/a.ts", &source)])
}

fn python(code: &str) -> Compared {
    let source = format!(
        r#"
import anthropic
REQUIRED = {{"id", "note"}}
TOOLS = [{{"name": "save", "description": "s", "input_schema": {{"type": "object", "properties": {{"id": {{"type": "string"}}, "note": {{"type": "string"}}}}, "required": ["id"]}}}}]
def save(args):
    {code}
    return db.save(id=args["id"], note=args.get("note"))
def run(messages):
    response = anthropic.Anthropic().messages.create(model="m", tools=TOOLS, messages=messages)
    for block in response.content:
        if block.type == "tool_use" and block.name == "save":
            return save(block.input)
"#
    );
    compared(&[("a.py", &source)])
}

/// `note` may be left out, and the code never does its work without it. `faults` have a twin that
/// asks for `id` alone, which the model must give.
fn told(run: fn(&str) -> Compared, faults: &[&str], fine: &[&str]) {
    for code in faults {
        let found = run(code);
        let said = found.differences.len() + found.held.len();
        assert_eq!((said, found.agree), (1, 0), "{code}: {:?}", found.lines());
        let twin = code
            .replace("[\"id\", \"note\"]", "[\"id\"]")
            .replace("(\"id\", \"note\")", "(\"id\",)")
            .replace("REQUIRED", "[\"id\"]");
        if twin != **code && !twin.contains("[\"id\"] -") && !twin.contains("[\"id\"].is") {
            let found = run(&twin);
            assert_eq!((found.agree, found.lines()), (1, vec![]), "{twin}");
        }
    }
    for code in fine {
        let found = run(code);
        assert_eq!((found.agree, found.lines()), (1, vec![]), "{code}");
    }
}

#[test]
fn missing_names_are_collected_in_typescript() {
    told(
        typescript,
        &[
            "const missing = REQUIRED.filter((key) => !args[key]); if (missing.length) throw new Error(missing.join());",
            "const missing = [\"id\", \"note\"].filter((key) => args[key] === undefined); if (missing.length > 0) throw new Error(missing.join());",
            "const missing = REQUIRED.filter((key) => { return !args[key]; }); if (missing.length !== 0) return { error: \"missing\" };",
            "if (REQUIRED.some((key) => !args[key])) throw new Error(\"missing\");",
            "if (!REQUIRED.every((key) => args[key])) throw new Error(\"missing\");",
            "const first = REQUIRED.find((key) => !args[key]); if (first) throw new Error(first);",
        ],
        &[
            "const missing = REQUIRED.filter((key) => !args[key]); if (missing.length) log(missing);",
            "const known = REQUIRED.filter((key) => args[key]); if (known.length === 0) throw new Error(\"nothing\");",
            "const missing = REQUIRED.filter((key) => !args[key]); if (missing.length === 2) throw new Error(\"nothing\");",
            "if (REQUIRED.every((key) => !args[key])) throw new Error(\"nothing\");",
        ],
    );
}

#[test]
fn missing_names_are_collected_in_python() {
    told(
        python,
        &[
            "missing = [key for key in (\"id\", \"note\") if key not in args]\n    if missing: raise ValueError(missing)",
            "missing = [key for key in REQUIRED if not args.get(key)]\n    if len(missing) > 0: raise ValueError(missing)",
            "if any(key not in args for key in REQUIRED): raise ValueError(\"missing\")",
            "if not all(key in args for key in REQUIRED): raise ValueError(\"missing\")",
            "missing = REQUIRED - args.keys()\n    if missing: raise ValueError(missing)",
            "missing = REQUIRED - set(args)\n    if missing: raise ValueError(missing)",
            "missing = REQUIRED.difference(args)\n    if missing: raise ValueError(missing)",
            "if not REQUIRED.issubset(args): raise ValueError(\"missing\")",
            "if not REQUIRED <= args.keys(): raise ValueError(\"missing\")",
        ],
        &[
            "missing = [key for key in REQUIRED if key not in args]\n    if missing: log(missing)",
            "missing = REQUIRED - args.keys()\n    if missing: log(missing)",
            "extra = args.keys() - REQUIRED\n    if extra: raise ValueError(extra)",
            "if not any(key in args for key in REQUIRED): raise ValueError(\"nothing\")",
            "missing = [key for key in REQUIRED if key not in args]\n    if len(missing) == 2: raise ValueError(\"nothing\")",
        ],
    );
}

#[test]
fn a_field_the_code_always_refuses_the_call_without_must_be_described() {
    for code in [
        "berth = args.get(\"berth\")\n    if not berth: raise ValueError(\"berth\")",
        "if \"berth\" not in args: raise ValueError(\"berth\")",
    ] {
        let found = python(code);
        assert_eq!(lines(&found).len(), 1, "{code}: {:?}", found.lines());
    }
    for code in [
        "berth = args.get(\"berth\")\n    if not berth: log(\"no berth\")",
        "berth = args.get(\"berth\", \"a\")\n    if not berth: raise ValueError(\"berth\")",
        "if DEEP:\n        if not args.get(\"berth\"): raise ValueError(\"berth\")",
    ] {
        assert!(lines(&python(code)).is_empty(), "{code}");
    }
}
