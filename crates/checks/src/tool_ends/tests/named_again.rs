//! A field whose name gets another value later on, and a tool with a name that a caller may change.

use super::compare_ecma::{compared, lines};

/// Tools that agree, faults for certain, and what nobody can tell.
fn told(file: &str, source: &str) -> (usize, usize, usize) {
    let found = compared(&[(file, source)]);
    println!("{:?} {:?}", lines(&found), found.not_compared);
    (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
    )
}

const PY: &str = r#"from mcp.server.fastmcp import FastMCP
mcp = FastMCP("x")
@mcp.tool()
async def moor(berth: str | None = None, ship: str = "a", often: bool = False) -> str:
    """Moors a ship."""
    BODY
"#;

const TS: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
export function register(server: McpServer) {
  server.registerTool("moor", { description: "b", inputSchema: { berth: z.string().optional(), often: z.boolean() } }, async (args) => {
    let { berth, often } = args;
    BODY
  });
}
"#;

#[test]
fn a_value_it_gets_later_hides_nothing() {
    for body in [
        "words = berth.split()\n    berth = (berth or '').strip()\n    return send(words, berth)",
        "berth = berth.strip()\n    return send(berth)",
        "words = berth.split()\n    if ship:\n        berth = ship\n    return send(words, berth)",
    ] {
        assert_eq!(told("a.py", &PY.replace("BODY", body)), (0, 1, 0), "{body}");
    }
    for body in [
        "const words = berth.split(\" \"); berth = (berth ?? \"\").trim(); return send(words, berth);",
        "berth = berth.trim(); return send(berth);",
        "const words = berth.split(\" \"); if (often) { berth = \"a\"; } return send(words, berth);",
    ] {
        assert_eq!(told("a.ts", &TS.replace("BODY", body)), (0, 1, 0), "{body}");
    }
}

#[test]
fn a_value_it_got_before_is_what_is_used() {
    for body in [
        "berth = (berth or '').strip()\n    return send(berth.split())",
        "if berth is None:\n        berth = 'a'\n    return send(berth.split())",
        "if not berth:\n        berth = ship\n    berth = berth.strip()\n    return send(berth)",
        "if berth is None:\n        return 'no'\n    berth = berth.strip()\n    return send(berth)",
        "berth = berth.strip() if berth else 'a'\n    return send(berth.split())",
        "for one in range(3):\n        if one:\n            send(berth.split())\n        berth = 'a'\n    return 'b'",
        "def later():\n        return berth.split()\n    berth = berth or 'a'\n    return send(later())",
    ] {
        assert_eq!(told("a.py", &PY.replace("BODY", body)).1, 0, "{body}");
    }
    for body in [
        "berth = (berth ?? \"\").trim(); return send(berth.split(\" \"));",
        "if (!berth) { berth = \"a\"; } berth = berth.trim(); return send(berth);",
        "berth ??= \"a\"; return send(berth.trim());",
        "berth = berth ? berth.trim() : \"a\"; return send(berth.trim());",
        "for (const one of [1, 2]) { if (one > 1) send(berth.trim()); berth = \"a\"; } return \"b\";",
        "const later = () => berth.trim(); berth = berth || \"a\"; return send(later());",
    ] {
        assert_eq!(told("a.ts", &TS.replace("BODY", body)).1, 0, "{body}");
    }
}

#[test]
fn a_name_that_may_change_leaves_the_tool_in() {
    for name in ["toolName || \"moor\"", "toolName ?? \"moor\""] {
        let source = TS
            .replace(
                "(server: McpServer)",
                "(server: McpServer, toolName?: string)",
            )
            .replace("registerTool(\"moor\"", &format!("registerTool({name}"));
        let asked = "return send((berth ?? \"\").trim(), often);";
        assert_eq!(told("a.ts", &source.replace("BODY", asked)), (1, 0, 0));
        let faulty = "return send(berth.trim(), often);";
        assert_eq!(told("a.ts", &source.replace("BODY", faulty)), (0, 1, 0));
    }
    // Nobody knows this one's name.
    let source = TS.replace("registerTool(\"moor\"", "registerTool(prefix() + \"moor\"");
    let faulty = "return send(berth.trim(), often);";
    let found = compared(&[("a.ts", &source.replace("BODY", faulty))]);
    assert_eq!((found.agree, found.not_read.len()), (0, 1));
}

/// What is worth a word about the text of a tool.
fn said_of_the_text(text: &str, decorator: &str) -> Vec<String> {
    let source = format!(
        "from mcp.server.fastmcp import FastMCP, Context\nmcp = FastMCP(\"x\")\n@mcp.tool({decorator})\nasync def moor(ctx: Context, berth: str, ship: str) -> str:\n    \"\"\"Moors a ship.\n\n{text}\n    \"\"\"\n    return send(berth.strip(), ship.strip())\n"
    );
    let found = compared(&[("a.py", &source)]);
    assert_eq!((found.agree, found.differences.len()), (1, 0), "{source}");
    found.notes.into_iter().map(|note| note.reason).collect()
}

#[test]
fn a_text_that_names_another_parameter_is_worth_a_word() {
    for text in [
        "    Args:\n        berth: Where\n        vessel: Which",
        "    Parameters:\n    - berth: Where\n    - vessel: Which",
        "    Parameters:\n    - berth: Where\n      it lies: here\n    - vessel (str): Which\n\n    Returns: nothing",
    ] {
        let said = said_of_the_text(text, "");
        assert_eq!(said.len(), 1, "{text}");
        assert!(said[0].contains("`vessel`") && said[0].contains("`ship`"));
        assert_eq!(said_of_the_text(text, "description=\"Moors.\"").len(), 0);
    }
    for text in [
        "    Args:\n        berth: Where\n        ship: Which",
        "    Args:\n        ctx: Unused\n        berth / ship: Both",
        // Some are left out.
        "    Args:\n        berth: Where",
        // What is inside of one.
        "    Args:\n        berth: Where\n        ship: Which\n        name: Its name",
        "    Args:\n        what you give: this\n        vessel: Which",
        "    Vessel: a ship",
    ] {
        assert_eq!(said_of_the_text(text, "").len(), 0, "{text}");
    }
}
