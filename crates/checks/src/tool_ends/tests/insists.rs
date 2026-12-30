//! Code that gives up without a field, though the description lets the model leave it out.

use super::compare_ecma::{compared, lines};

/// What is certain, what a person decides, and the rest, for a tool whose `body` is `about`.
fn told(source: &str, about: &str) -> (Vec<String>, usize, usize) {
    let is_python = source.contains("def ");
    let source = source.replace("ABOUT", about);
    let found = compared(&[(if is_python { "a.py" } else { "a.ts" }, &source)]);
    (lines(&found), found.held.len(), found.agree)
}

fn ts(body: &str) -> String {
    r#"import Anthropic from "@anthropic-ai/sdk";
const tools = [{ name: "note", description: "b", input_schema: { type: "object", properties: { title: { type: "string" }, body: { type: "string" } }, required: ["title"] } }];
const text = (v: unknown, name: string): string => { if (typeof v !== "string") throw new Error(name); return v; };
const parsed = (v: unknown, name: string) => { if (!v) return ""; return String(v); };
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type === "tool_use" && block.name === "note") out.push(note(block.input));
  }
}
function note(input) {
  BODY
}
"#
    .replace(r#"body: { type: "string" }"#, "body: ABOUT")
    .replace("BODY", body)
}

const TEXT: &str = r#"{ type: "string" }"#;
const OBJECT: &str = r#"{ type: "object" }"#;

#[test]
fn a_person_decides_about_a_field_the_code_refuses_to_do_without() {
    for body in [
        "return save(input.title, text(input.body, \"body\"));",
        "if (!input.body) throw new Error(\"no body\"); return save(input.title, input.body);",
        "if (typeof input.body !== \"string\") throw new Error(\"no body\"); return save(input.title, input.body);",
        "if (!input.body) return { error: \"body is required\" }; return save(input.title, input.body);",
        "if (!input.title) throw new Error(\"no title\"); if (!input.body) throw new Error(\"no body\"); return save(input.title, input.body);",
        "if (!input.title || input.body === undefined) { throw new Error(\"no\"); } return save(input.title, input.body);",
        "const { title, body } = input; if (!body) throw new Error(\"no body\"); return save(title, body);",
        "if (input.body) { return save(input.title, input.body); } else { throw new Error(\"no body\"); }",
    ] {
        assert_eq!(told(&ts(body), TEXT), (vec!["note wants body a.ts:2 a.ts:12".to_string()], 1, 0), "{body}");
    }
}

#[test]
fn a_kind_the_code_always_refuses_is_a_fault() {
    for body in [
        "return save(input.title, text(input.body, \"body\"));",
        "if (typeof input.body !== \"string\") throw new Error(\"no body\"); return save(input.title, input.body);",
    ] {
        let (found, held, _) = told(&ts(body), OBJECT);
        assert_eq!((found.len(), held), (1, 0), "{found:?}");
        assert!(found[0].contains("body is an object, checked as a text"), "{found:?}");
    }
    let list = "if (!Array.isArray(input.body)) throw new Error(\"no list\"); return save(input.title, input.body);";
    assert_eq!(told(&ts(list), TEXT).0.len(), 1);
}

#[test]
fn code_that_does_without_it_agrees() {
    for body in [
        "return save(input.title, parsed(input.body, \"body\"));",
        "if (!input.body) return save(input.title, \"\"); return save(input.title, input.body);",
        "if (!input.body && !input.title) throw new Error(\"nothing\"); return save(input.title, input.body);",
        "if (input.title === \"long\" && !input.body) throw new Error(\"no body\"); return save(input.title, input.body);",
        "if (input.title === \"long\") { if (!input.body) throw new Error(\"no body\"); } return save(input.title, input.body ?? \"\");",
        "if (input.body !== undefined && typeof input.body !== \"string\") throw new Error(\"no text\"); return save(input.title, input.body);",
        "const body = input.body || \"none\"; if (!body) throw new Error(\"no body\"); return save(input.title, body);",
        "const body = input.body ?? known.body ?? null; if (!body) throw new Error(\"no body\"); return save(input.title, body);",
        "if (input.title === \"long\") return long(input); return save(input.title, \"\"); function long(given) { if (!given.body) throw new Error(\"no body\"); return save(given.title, given.body); }",
        "let body = input.body; if (!body) body = \"none\"; if (!body) throw new Error(\"no body\"); return save(input.title, body);",
    ] {
        assert_eq!(told(&ts(body), TEXT), (vec![], 0, 1), "{body}");
    }
    let made = "let body = input.body; if (typeof body === \"string\") body = JSON.parse(body); if (!Array.isArray(body)) throw new Error(\"no list\"); return save(input.title, body);";
    let (found, held, _) = told(&ts(made), TEXT);
    assert_eq!((found, held), (vec![], 0));
}

#[test]
fn the_same_in_python() {
    let py = |body: &str| {
        let body: String = body.lines().map(|line| format!("    {line}\n")).collect();
        r#"import anthropic
TOOLS = [{"name": "note", "description": "b", "input_schema": {"type": "object", "properties": {"title": {"type": "string"}, "body": ABOUT}, "required": ["title"]}}]
def text(value, name):
    if not isinstance(value, str):
        raise ValueError(name)
    return value
def note(args):
BODY
def turn(messages):
    reply = anthropic.Anthropic().messages.create(model="m", max_tokens=9, messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use" and block.name == "note":
            messages.append(note(block.input))
"#
        .replace("BODY\n", &body)
    };
    let kind = r#"{"type": "string"}"#;
    for body in [
        "if not args.get(\"body\"):\n    raise ValueError(\"no body\")\nreturn save(args[\"title\"], args[\"body\"])",
        "body = args.get(\"body\")\nif not body:\n    return {\"error\": \"body is required\"}\nreturn save(args[\"title\"], body)",
        "body = args.get(\"body\")\nif body is None:\n    raise ValueError(\"no body\")\nreturn save(args[\"title\"], body)",
        "return save(args[\"title\"], text(args.get(\"body\"), \"body\"))",
    ] {
        let (found, held, _) = told(&py(body), kind);
        assert_eq!((found.len(), held), (1, 1), "{body}: {found:?}");
    }
    for body in [
        "body = args.get(\"body\")\nif not body:\n    return save(args[\"title\"], \"\")\nreturn save(args[\"title\"], body)",
        "body = args.get(\"body\")\nif args[\"title\"] == \"long\" and not body:\n    raise ValueError(\"no body\")\nreturn save(args[\"title\"], body)",
        "body = args.get(\"body\") or known.body or None\nif not body:\n    raise ValueError(\"no body\")\nreturn save(args[\"title\"], body)",
        "body = args.get(\"body\") or \"none\"\nif not body:\n    raise ValueError(\"no body\")\nreturn save(args[\"title\"], body)",
    ] {
        assert_eq!(told(&py(body), kind), (vec![], 0, 1), "{body}");
    }
    let (found, held, _) = told(
        &py("return save(args[\"title\"], text(args.get(\"body\"), \"body\"))"),
        r#"{"type": "object"}"#,
    );
    assert_eq!((found.len(), held), (1, 0), "{found:?}");
}
