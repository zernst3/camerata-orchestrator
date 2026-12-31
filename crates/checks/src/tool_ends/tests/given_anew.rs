//! A field that the code turns into another thing: `mails = json.loads(mails)`. What the code does
//! with that says nothing about the field, and what it does before still does.

use super::compare_ecma::{compared, lines};

fn told(file: &str, source: &str) -> (Vec<String>, usize, usize) {
    let found = compared(&[(file, source)]);
    (lines(&found), found.agree, found.not_compared.len())
}

fn py(body: &str) -> (Vec<String>, usize, usize) {
    let body = body.replace('\n', "\n    ");
    let source = format!(
        r#"
import json
from typing import Literal, Optional
from langchain_core.tools import tool
@tool
def inbox(mails: str, days: int, ids: list[str], mode: Literal["fast", "slow"], port: Optional[str] = None) -> str:
    """d"""
    keep(mails, days, ids, mode, port)
    {body}
"#
    );
    told("a.py", &source)
}

fn ts(body: &str) -> (Vec<String>, usize, usize) {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
function listOf(raw: string) {{ const parsed = JSON.parse(raw); return parsed.map((one) => one.id); }}
export const inbox = tool({{ description: "d", inputSchema: z.object({{ mails: z.string(), ids: z.array(z.string()) }}), execute: async (args) => {{
  let {{ mails, ids }} = args;
  keep(mails, ids);
  {body}
}} }});
"#
    );
    told("a.ts", &source)
}

#[test]
fn another_thing_under_the_same_name() {
    for body in [
        "mails = json.loads(mails)\nreturn mails.items()",
        "mails = split(mails)\nreturn mails.append(1)",
        "mails = mails.split(\",\")\nmails.append(\"x\")\nreturn mails",
        "mails: list = json.loads(mails)\nreturn mails.append(1)",
        "mails, rest = split(mails)\nreturn mails.append(1)",
        "try:\n    mails = json.loads(mails)\nexcept ValueError:\n    mails = []\nreturn mails.append(1)",
        "with open(mails) as mails:\n    return mails.append(1)",
        "for mails in ids:\n    mails.append(1)",
        "if (mails := json.loads(mails)):\n    return mails.append(1)",
        "days = str(days)\nreturn days.strip()",
        "days = f\"{days}\"\nreturn days.strip()",
        "ids = \",\".join(ids)\nreturn ids.strip()",
        "mode = MODES[mode]\nif mode == \"quick\":\n    return 1",
        "mode = mode.upper()\nif mode == \"FAST\":\n    return 1",
        "port = find(port)\nif not port:\n    raise ValueError(\"no such port\")\nreturn 1",
    ] {
        assert_eq!(py(body), (vec![], 1, 0), "{body}");
    }
    for body in [
        "const all = JSON.parse(mails); return all.map(f);",
        "return JSON.parse(mails).map(f);",
        "return listOf(mails);",
        "return (JSON.parse(mails) as string[]).map(f);",
        "const all = short ? JSON.parse(mails) : mails; return all.map(f);",
        "const all = parsed(mails) ?? mails; return all.map(f);",
        "const all = parsed(mails) || mails; return all.map(f);",
        "const all = isText ? [mails] : mails; return all.map(f);",
        "mails = JSON.parse(mails); return mails.map(f);",
    ] {
        assert_eq!(ts(body), (vec![], 1, 0), "{body}");
    }
}

/// What the code does with the field itself is a fault as before.
#[test]
fn the_field_itself() {
    for body in [
        "return mails.append(1)",
        "mails.append(1)\nmails = json.loads(mails)\nreturn mails",
        "return days.strip()",
        "mode = mode.strip()\nif mode == \"quick\":\n    return 1",
    ] {
        let found = py(body);
        assert_eq!((found.0.len(), found.1), (1, 0), "{body}: {found:?}");
    }
    for body in [
        "return mails.map(f);",
        "const all = mails ?? []; return all.map(f);",
        "return JSON.parse(mails.map(f));",
        "return ids.trim();",
    ] {
        let found = ts(body);
        assert_eq!((found.0.len(), found.1), (1, 0), "{body}: {found:?}");
    }
}

/// Without the spaces it is still the field, so a refusal without it is one of the field.
#[test]
fn a_cleaned_field_that_is_refused() {
    for cleaned in [
        "(port or \"\").strip()",
        "port.strip() if port else None",
        "(port or \"\").lower()",
    ] {
        let body =
            format!("port = {cleaned}\nif not port:\n    raise ValueError(\"port\")\nreturn port");
        let found = py(&body);
        assert_eq!((found.1, found.2), (0, 0), "{body}: {found:?}");
    }
}

/// Some models put the arguments one step deeper, and the code takes them there.
#[test]
fn arguments_in_an_envelope() {
    let told = |read: &str| {
        ts(&format!(
            "const inner = args.arguments ? args.arguments : args.args ? args.args : args; return go(inner.{read}, inner.ids);"
        ))
    };
    assert_eq!(told("mails.trim()"), (vec![], 1, 0));
    // Whether the outer or the inner ones have it is not known.
    let found = told("letters.trim()");
    assert_eq!((found.0.len(), found.1, found.2), (0, 0, 1), "{found:?}");
}
