//! Code that refuses the arguments by a check of its own, in the forms people write.

use super::compare_ecma::{compared, lines};

const TS: &str = r#"import Anthropic from "@anthropic-ai/sdk";
const tools = [{ name: "note", description: "b", input_schema: { type: "object", properties: { title: { type: "string" }, tag: ABOUT }, required: ["title"] } }];
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type === "tool_use" && block.name === "note") out.push(note(block.input));
  }
}
function note(args) {
  BODY
  return save(args.title, args.tag);
}
"#;

const PY: &str = r#"import anthropic
TOOLS = [{"name": "note", "description": "b", "input_schema": {"type": "object", "properties": {"title": {"type": "string"}, "tag": ABOUT}, "required": ["title"]}}]
def note(args):
    BODY
    return save(args["title"], args.get("tag"))
def turn(messages):
    reply = anthropic.Anthropic().messages.create(model="m", max_tokens=9, messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use" and block.name == "note":
            messages.append(note(block.input))
"#;

/// The lines told, how many of them a person decides, and the notes, for a tool with this check
/// whose `tag` is of this kind.
fn told(check: &str, kind: &str) -> (Vec<String>, usize, usize) {
    let is_python = check.contains("raise") || check.contains("assert") || check.contains("    ");
    let (file, source) = if is_python {
        ("a.py", PY)
    } else {
        ("a.ts", TS)
    };
    let source = source.replace("ABOUT", &format!("{{ \"type\": \"{kind}\" }}"));
    let found = compared(&[(file, &source.replace("BODY", check))]);
    assert_eq!(found.not_compared.len(), 0, "{check}: {found:#?}");
    (lines(&found), found.held.len(), found.notes.len())
}

#[test]
fn another_kind_is_refused_though_none_is_fine() {
    for check in [
        "if (args.tag !== undefined && typeof args.tag !== \"string\") throw new Error(\"tag\");",
        "if (typeof args.tag !== \"string\" && args.tag != null) throw new Error(\"tag\");",
        "if (args.tag && typeof args.tag !== \"string\") throw new Error(\"tag\");",
        "if (\"tag\" in args && typeof args.tag !== \"string\") throw new Error(\"tag\");",
        "if (typeof args.tag !== \"undefined\" && typeof args.tag !== \"string\") throw new Error(\"tag\");",
        "const { tag } = args; if (tag !== undefined && typeof tag !== \"string\") throw new Error(\"tag\");",
        "if (args.tag === undefined || typeof args.tag === \"string\") { log(1); } else { throw new Error(\"tag\"); }",
        "if args.get(\"tag\") is not None and not isinstance(args.get(\"tag\"), str):\n        raise ValueError(\"tag\")",
        "tag = args.get(\"tag\")\n    if tag and not isinstance(tag, str):\n        raise ValueError(\"tag\")",
        "if \"tag\" in args and not isinstance(args[\"tag\"], str):\n        raise ValueError(\"tag\")",
        "if not (args.get(\"tag\") is None or isinstance(args.get(\"tag\"), str)):\n        raise ValueError(\"tag\")",
    ] {
        let (lines, held, _) = told(check, "integer");
        assert_eq!((lines.len(), held), (1, 0), "{check}: {lines:?}");
        assert!(lines[0].contains("checked as a text"), "{lines:?}");
        assert_eq!(told(check, "string"), (vec![], 0, 0), "{check}");
    }
    // Asked together with something else, it is refused only at times.
    for check in [
        "if (args.title === \"long\" && typeof args.tag !== \"string\") throw new Error(\"tag\");",
        "if (strict && args.tag !== undefined && typeof args.tag !== \"string\") throw new Error(\"tag\");",
        "tag = args.get(\"tag\")\n    if strict and not isinstance(tag, str):\n        raise ValueError(\"tag\")",
    ] {
        assert_eq!(told(check, "integer").0.len(), 0, "{check}");
    }
}

#[test]
fn a_number_that_must_be_one() {
    let check = "if (!Number.isFinite(args.tag)) throw new Error(\"tag\");";
    assert!(told(check, "string").0[0].contains("checked as a number"));
    // It can be left out, and the code gives up then.
    assert_eq!(told(check, "integer").1, 1);
    let after =
        "const tag = Number(args.tag); if (!Number.isFinite(tag)) throw new Error(\"tag\");";
    assert_eq!(told(after, "string").0.len(), 0);
}

#[test]
fn a_key_that_must_be_there() {
    for check in [
        "if (!(\"tag\" in args)) throw new Error(\"tag\");",
        "if (!args.hasOwnProperty(\"tag\")) throw new Error(\"tag\");",
        "for (const key of [\"title\", \"tag\"]) { if (!(key in args)) throw new Error(key); }",
        "for (const key of [\"title\", \"tag\"]) { if (!args[key]) throw new Error(key); }",
        "for (const key of [\"title\", \"tag\"]) { if (args[key] === undefined) throw new Error(key); }",
        "[\"title\", \"tag\"].forEach((key) => { if (!args[key]) throw new Error(key); });",
        "if \"tag\" not in args:\n        raise ValueError(\"tag\")",
        "if not \"tag\" in args:\n        raise ValueError(\"tag\")",
        "for key in (\"title\", \"tag\"):\n        if key not in args:\n            raise ValueError(key)",
        "for key in (\"title\", \"tag\"):\n        if not args.get(key):\n            raise ValueError(key)",
        "assert args.get(\"tag\")",
        "assert \"tag\" in args, \"tag\"",
    ] {
        let (lines, held, _) = told(check, "string");
        assert_eq!((lines.len(), held), (1, 1), "{check}: {lines:?}");
        assert!(lines[0].contains("wants tag"), "{lines:?}");
    }
    // Code that only asks, or puts something in, wants nothing.
    for check in [
        "if (!(\"tag\" in args)) args.tag = \"none\";",
        "if (\"tag\" in args) log(args.tag);",
        "for (const key of [\"title\", \"tag\"]) { if (!(key in args)) log(key); }",
        "for (const key of [\"title\"]) { if (!(key in args)) throw new Error(key); }",
        "if \"tag\" not in args:\n        print(\"none\")\n    pass",
        "for key in (\"title\",):\n        if key not in args:\n            raise ValueError(key)",
        "assert args.get(\"title\")",
    ] {
        assert_eq!(told(check, "string").0.len(), 0, "{check}");
    }
}

/// A field the code cannot do without, and that no description has, is a fault also when the code
/// only asks for its key.
#[test]
fn a_key_that_nobody_describes() {
    for (file, source, check) in [
        ("a.ts", TS, "if (!(\"label\" in args)) throw new Error(\"label\");"),
        ("a.py", PY, "if \"label\" not in args:\n        raise ValueError(\"label\")"),
        ("a.py", PY, "for key in (\"title\", \"label\"):\n        if key not in args:\n            raise ValueError(key)"),
    ] {
        let source = source.replace("ABOUT", "{ \"type\": \"string\" }");
        let found = compared(&[(file, &source.replace("BODY", check))]);
        let lines = lines(&found);
        assert_eq!((lines.len(), found.held.len()), (1, 0), "{check}: {lines:?}");
        assert!(lines[0].contains("label"), "{lines:?}");
    }
}

#[test]
fn a_yes_or_no_that_must_be_yes_is_said_beside_the_tool() {
    let required = |source: &str| source.replace("[\"title\"]", "[\"title\", \"tag\"]");
    for (file, source, check) in [
        ("a.ts", TS, "if (!args.tag) throw new Error(\"sure?\");"),
        (
            "a.py",
            PY,
            "if not args.get(\"tag\"):\n        raise ValueError(\"sure?\")",
        ),
    ] {
        let source = required(source).replace("ABOUT", "{ \"type\": \"boolean\" }");
        let found = compared(&[(file, &source.replace("BODY", check))]);
        assert_eq!(lines(&found).len(), 0, "{found:#?}");
        assert_eq!(found.notes.len(), 1, "{found:#?}");
        assert!(found.notes[0]
            .reason
            .contains("gives up when `tag` is false"));
    }
}

/// What is thrown and caught in one place, where the code goes on without the field, and an empty
/// text that is refused, ask for nothing.
#[test]
fn a_check_that_ends_nothing_asks_for_nothing() {
    for check in [
        "try { if (!args.tag) throw new Error(\"tag\"); } catch { args.tag = \"none\"; }",
        "if (args.tag === \"\") throw new Error(\"empty\");",
        "try:\n        if not args.get(\"tag\"):\n            raise ValueError(\"tag\")\n    except ValueError:\n        args[\"tag\"] = \"none\"",
        "if args.get(\"tag\") == \"\":\n        raise ValueError(\"empty\")",
    ] {
        assert_eq!(told(check, "string").0.len(), 0, "{check}");
    }
    let empty =
        "tag = args.get(\"tag\", \"\")\n    if tag == \"\":\n        raise ValueError(\"tag\")";
    assert_eq!(told(empty, "string").1, 1);
}
