//! Tools that hand all arguments to code that is not read, after they did something with them.

use super::compare_ecma::{compared, lines};

const TS: &str = r#"
import { tool } from "ai";
import { z } from "zod";
import { client } from "remote-kit";
export const tools = {
  save: tool({
    description: "b",
    inputSchema: z.object({ id: z.string(), note: z.string().optional() }),
    execute: async (args: any) => {
      BODY
    },
  }),
};
"#;

const PY: &str = r#"
import json
from openai import OpenAI
from remote_kit import client
TOOLS = [{"type": "function", "function": {"name": "save", "description": "b", "parameters": {"type": "object", "properties": {"id": {"type": "string"}, "note": {"type": "string"}}, "required": ["id"]}}}]
def save(args):
    BODY
def turn(messages):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        if t.function.name == "save":
            messages.append({"role": "tool", "content": json.dumps(save(args))})
"#;

/// The faults, and how many tools stay open.
fn told(file: &str, frame: &str, body: &str) -> (usize, usize) {
    let found = compared(&[(file, &frame.replace("BODY", body))]);
    println!("{body}\n  {:?} {:?}", lines(&found), found.not_compared);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn what_stands_before_it_is_compared() {
    for body in [
        "return client.save(args.harbour.trim(), args);",
        "const h = args.harbour.trim();\n return client.save({ ...args, h });",
        "if (!args.harbour) throw new Error(\"x\");\n return client.save(args);",
        "const { harbour, ...rest } = args;\n return client.save(harbour.trim(), rest);",
        "const h = args.note.trim();\n return client.save(args, h);",
    ] {
        assert_eq!(told("a.ts", TS, body), (1, 0), "{body}");
    }
    for body in [
        "return client.save(args[\"harbour\"].strip(), args)",
        "h = args[\"harbour\"]\n    return client.save({**args, \"h\": h})",
        "return client.save(harbour=args[\"harbour\"], **args)",
        "h = args[\"note\"].strip()\n    return client.save(args, h)",
    ] {
        assert_eq!(told("a.py", PY, body), (1, 0), "{body}");
    }
}

#[test]
fn what_the_other_code_may_have_changed_stays_open() {
    for body in [
        "return client.save(args);",
        "client.fill(args);\n return client.save(args.harbour.trim());",
        "client.fill(args); return client.save(args.harbour.trim());",
        "const h = args.harbour ?? \"x\";\n return client.save(args, h);",
        "args.harbour = client.pick();\n return client.save(args.harbour.trim(), args);",
        "const h = args.note?.trim();\n return client.save(args, h);",
    ] {
        assert_eq!(told("a.ts", TS, body), (0, 1), "{body}");
    }
    for body in [
        "return client.save(args)",
        "client.fill(args)\n    return client.save(args[\"harbour\"])",
        "args = client.fill(args)\n    return client.save(args[\"harbour\"], args)",
        "args[\"harbour\"] = client.pick()\n    return client.save(args[\"harbour\"], args)",
        "h = args.get(\"note\")\n    return client.save(args, h)",
    ] {
        assert_eq!(told("a.py", PY, body), (0, 1), "{body}");
    }
}
