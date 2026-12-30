//! Code that gives up at a text the description allows: `else: raise ValueError("unknown kind")`.

use super::compare_ecma::{compared, lines};

const TS: &str = r#"
import { tool } from "ai";
import { z } from "zod";
const TABLE: Record<string, number> = { ship: 1, ferry: 2 };
const KINDS = ["ship", "ferry"];
export const tools = {
  book: tool({
    description: "b",
    inputSchema: z.object({ id: z.string(), kind: z.enum(["ferry", "plane", "ship"])OPTIONAL }),
    execute: async (args) => {
      BODY
    },
  }),
};
"#;

const PY: &str = r#"
import json
from openai import OpenAI
TABLE = {"ship": 1, "ferry": 2}
KINDS = ("ship", "ferry")
TOOLS = [{"type": "function", "function": {"name": "book", "description": "b", "parameters": {"type": "object", "properties": {"id": {"type": "string"}, "kind": {"type": "string", "enum": ["ferry", "plane", "ship"]}}, "required": ["id"OPTIONAL]}}}]
def book(args):
    BODY
def turn(messages):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        if t.function.name == "book":
            messages.append({"role": "tool", "content": json.dumps(book(args))})
"#;

fn told(file: &str, frame: &str, optional: &str, body: &str) -> Vec<String> {
    let source = frame.replace("BODY", body).replace("OPTIONAL", optional);
    let found = compared(&[(file, &source)]);
    println!("{body}\n  {:?} {:?}", lines(&found), found.not_compared);
    assert_eq!(found.not_compared.len(), 0, "{body}");
    lines(&found)
}

fn ts(body: &str) -> Vec<Vec<String>> {
    ["", ".optional()"]
        .map(|optional| told("a.ts", TS, optional, body))
        .to_vec()
}

fn py(body: &str) -> Vec<Vec<String>> {
    [", \"kind\"", ""]
        .map(|optional| told("a.py", PY, optional, body))
        .to_vec()
}

fn is_plane_refused(found: &[Vec<String>]) -> bool {
    let is_it =
        |one: &Vec<String>| one.len() == 1 && one[0].contains("kind") && one[0].contains("plane");
    found.iter().all(is_it)
}

#[test]
fn a_text_the_code_gives_up_at_is_a_fault_in_typescript() {
    for body in [
        "if (args.kind === \"plane\") throw new Error(\"no planes\"); return db.book(args.id, args.kind);",
        "if (args.kind && !KINDS.includes(args.kind)) throw new Error(\"no\"); return db.book(args.id, args.kind);",
        "if (args.kind !== undefined && !(args.kind in TABLE)) { return { error: \"unknown kind\" }; } return db.book(args.id, args.kind);",
        "const isKnown = !args.kind || KINDS.includes(args.kind); if (!isKnown) return { success: false, error: `${args.kind} is not known` }; return db.book(args.id, args.kind);",
        "switch (args.kind) { case \"ship\": return db.ship(args.id); case \"ferry\": case undefined: return db.ferry(args.id); default: throw new Error(\"unknown\"); }",
        "if (args.kind === \"ship\") { return db.ship(args.id); } else if (args.kind === \"ferry\") { return db.ferry(args.id); } throw new Error(\"unknown\");",
        "const { id, kind } = args; if (kind === \"ship\") return db.ship(id); if (kind === \"ferry\" || !kind) return db.ferry(id); return `Error: unknown kind ${kind}`;",
        "if (!args.id) throw new Error(\"no id\"); if (args.kind === \"plane\") throw new Error(\"no planes\"); return db.book(args.id, args.kind);",
    ] {
        let found = ts(body);
        assert!(is_plane_refused(&found), "{body} {found:?}");
    }
}

#[test]
fn a_text_the_code_gives_up_at_is_a_fault_in_python() {
    for body in [
        "if args.get(\"kind\") == \"plane\":\n        raise ValueError(\"no planes\")\n    return db.book(args[\"id\"], args.get(\"kind\"))",
        "kind = args.get(\"kind\", \"ship\")\n    if kind not in KINDS:\n        raise ValueError(\"no\")\n    return db.book(args[\"id\"], kind)",
        "kind = args.get(\"kind\") or \"ship\"\n    if kind not in TABLE:\n        return {\"error\": f\"{kind} is not known\"}\n    return db.book(args[\"id\"], kind)",
        "kind = args.get(\"kind\", \"ship\")\n    if kind == \"ship\":\n        return db.ship(args[\"id\"])\n    elif kind == \"ferry\":\n        return db.ferry(args[\"id\"])\n    else:\n        return f\"Unknown kind: {kind}\"",
        "kind = args.get(\"kind\", \"ship\")\n    if kind == \"ship\":\n        return db.ship(args[\"id\"])\n    if kind == \"ferry\":\n        return db.ferry(args[\"id\"])\n    raise ValueError(\"unknown\")",
        "kind = args.get(\"kind\", \"ship\")\n    match kind:\n        case \"ship\" | \"ferry\":\n            return db.book(args[\"id\"], kind)\n        case _:\n            raise ValueError(\"unknown\")",
        "if args.get(\"kind\") and args[\"kind\"] != \"ferry\" and args[\"kind\"] != \"ship\":\n        raise ValueError(\"no\")\n    return db.book(args[\"id\"], args.get(\"kind\"))",
        "kind = args.get(\"kind\", \"ship\")\n    assert kind in KINDS\n    return db.book(args[\"id\"], kind)",
    ] {
        let found = py(body);
        assert!(is_plane_refused(&found), "{body} {found:?}");
    }
}

#[test]
fn code_that_takes_every_text_agrees() {
    for body in [
        "if (args.kind === \"plane\" && !args.id) throw new Error(\"no id\"); return db.book(args.id, args.kind);",
        "if (args.id === \"x\") { if (args.kind === \"plane\") throw new Error(\"no planes\"); } return db.book(args.id, args.kind);",
        "if (args.kind === \"plane\") return db.plane(args.id); if (args.kind === \"plane\") throw new Error(\"never\"); return db.book(args.id, args.kind);",
        "if (args.kind === \"plane\") { return { rows: await db.planes(args.id), error: null }; } return db.book(args.id, args.kind);",
        "switch (args.kind) { case \"ship\": return db.ship(args.id); case \"ferry\": return db.ferry(args.id); case \"plane\": return db.plane(args.id); default: throw new Error(\"unknown\"); }",
        "const kinds = await db.kinds(); if (args.kind && !kinds.includes(args.kind)) throw new Error(\"no\"); return db.book(args.id, args.kind);",
        "if (process.env.SHIPS_ONLY) { if (args.kind === \"plane\") throw new Error(\"no planes\"); } return db.book(args.id, args.kind);",
        "if (args.kind !== \"plane\") { return other(args); } return db.plane(args.id); function other(args: any) { if (args.kind === \"plane\") throw new Error(\"never\"); return db.book(args.id, args.kind); }",
        "let kind = args.kind ?? \"ship\"; if (kind === \"plane\") kind = \"ship\"; if (kind === \"plane\") throw new Error(\"never\"); return db.book(args.id, kind);",
        "if (args.kind === \"plane\") log(\"a plane\"); return db.book(args.id, args.kind);",
    ] {
        assert_eq!(ts(body), vec![Vec::<String>::new(); 2], "{body}");
    }
    for body in [
        "if args.get(\"kind\") == \"plane\" and not args[\"id\"]:\n        raise ValueError(\"no id\")\n    return db.book(args[\"id\"], args.get(\"kind\"))",
        "kind = args.get(\"kind\", \"ship\")\n    if kind == \"plane\":\n        kind = \"ship\"\n    if kind not in KINDS:\n        raise ValueError(\"never\")\n    return db.book(args[\"id\"], kind)",
        "kind = args.get(\"kind\", \"ship\")\n    if kind not in db.kinds():\n        raise ValueError(\"no\")\n    return db.book(args[\"id\"], kind)",
        "kind = args.get(\"kind\", \"ship\")\n    if kind == \"plane\":\n        return {\"rows\": db.planes(args[\"id\"]), \"error\": None}\n    return db.book(args[\"id\"], kind)",
        "kind = args.get(\"kind\", \"ship\")\n    if db.is_small:\n        if kind == \"plane\":\n            raise ValueError(\"no\")\n    return db.book(args[\"id\"], kind)",
    ] {
        assert_eq!(py(body), vec![Vec::<String>::new(); 2], "{body}");
    }
}
