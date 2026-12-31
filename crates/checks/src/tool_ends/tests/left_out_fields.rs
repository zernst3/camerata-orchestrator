//! Fields that the model may leave out, and code that never asks whether they are there.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn tool(fields: &str, code: &str) -> Compared {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
export const search = tool({{ description: "s", inputSchema: z.object({{ {fields} }}), execute: async (args) => {{ {code} }} }});
function typed(text: string) {{ return db.search("ships", {{ text }}); }}
function same(wanted: string) {{ const all = []; for (const ship of ships) if (ship.text === wanted) all.push(ship); return all; }}
function loose(text?: string) {{ return db.search("ships", {{ text }}); }}
function either(text: string | undefined) {{ return db.search("ships", {{ text }}); }}
"#
    );
    compared(&[("src/a.ts", &source)])
}

const MAY: &str = "text: z.string().optional()";
const MUST: &str = "text: z.string()";

#[test]
fn a_function_of_the_app_that_takes_no_missing_value_is_a_fault() {
    for code in [
        "return typed(args.text);",
        "const { text } = args; return typed(text);",
        "return pages.slice(Number(args.text));",
        "return same(args.text);",
    ] {
        let found = lines(&tool(MAY, code));
        assert!(
            found.len() == 1 && found[0].contains("may lack text"),
            "{code}: {found:?}"
        );
        let correct = tool(MUST, code);
        assert_eq!((correct.agree, correct.lines()), (1, vec![]), "{code}");
    }
    for code in [
        "return loose(args.text);",
        "return either(args.text);",
        "return typed(args.text ?? \"\");",
        "if (!args.text) return null; return typed(args.text);",
        "return db.search(\"ships\", { text: args.text });",
    ] {
        let found = tool(MAY, code);
        assert_eq!((found.agree, found.lines()), (1, vec![]), "{code}");
    }
}

#[test]
fn a_function_that_is_not_shown_leaves_it_open() {
    for code in [
        "return find(args.text);",
        "return fetch(`https://port.example/${args.text}`);",
        "const { text } = args; return db.find(text);",
    ] {
        let found = tool(MAY, code);
        let open: Vec<&str> = found
            .not_compared
            .iter()
            .map(|one| one.reason.as_str())
            .collect();
        assert_eq!(open.len(), 1, "{code}: {found:?}");
        assert!(
            open[0].starts_with("the model may leave out `text`"),
            "{open:?}"
        );
        assert!(lines(&found).is_empty(), "{code}");
        assert_eq!(tool(MUST, code).agree, 1, "{code}");
    }
    // Two fields of one tool are one question.
    let two = tool(
        "text: z.string().optional(), port: z.string().optional()",
        "await find(args.text); return find(args.port);",
    );
    assert_eq!(two.not_compared.len(), 1);
    assert!(two.not_compared[0].reason.contains("`port`, `text`"));
}

#[test]
fn code_that_asks_first_leaves_nothing_open() {
    for code in [
        "if (!args.text) return null; return find(args.text);",
        "if (args.text === undefined && args.port === undefined) throw new Error(\"one of them\"); return find(args.text);",
        "return args.text ? find(args.text) : null;",
        "return args.text !== undefined && find(args.text);",
        "return find(z.string().nullish().parse(args.text));",
        "return find(args.text || \"\");",
    ] {
        let found = tool(&format!("{MAY}, port: z.string().optional()"), code);
        assert!(found.not_compared.is_empty(), "{code}: {:?}", found.lines());
        assert!(lines(&found).iter().all(|line| !line.contains("may lack")), "{code}");
    }
}
