//! A described tool that nothing runs, where the code that picks gives up at a name it does not
//! know. What else gets the call on the way there does not run the tool. Where something may still
//! run it, the tool stays open.

use super::compare_ecma::{compared, lines};

const TOOLS: &str = r#"
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { CallToolRequestSchema, ListToolsRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import { run } from "./run.js";
const server = new Server({ name: "harbour", version: "1" });
const place = { type: "object", properties: { port: { type: "string" } }, required: ["port"] };
server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: [
  { name: "tides", description: "t", inputSchema: place },
  { name: "winds", description: "w", inputSchema: place },
  { name: "berths", description: "b", inputSchema: place },
] }));
"#;

/// The three tools, code that gets each call as `name` and `args`, and code that runs them.
fn script(handler: &str, run: &str) -> (Vec<String>, usize) {
    let main = format!(
        "{TOOLS}server.setRequestHandler(CallToolRequestSchema, async (request) => {{\n  const {{ name, arguments: args }} = request.params;\n  {handler}\n}});\n"
    );
    let found = compared(&[("src/index.ts", &main), ("src/run.ts", run)]);
    (lines(&found), found.not_compared.len())
}

/// `before` stands before the `switch`, `last` is its `default`. `berths` is run as `berth`.
fn switch(before: &str, last: &str) -> String {
    format!(
        r#"
import {{ page }} from "./page";
async function ready(args) {{ return page.open(args); }}
async function ask(path, args) {{ return fetch(path, {{ method: "POST", body: JSON.stringify(args) }}); }}
export async function run(name, args) {{
  {before}
  switch (name) {{
    case "tides": return ask("/tides", {{ port: args.port }});
    case "winds": return ask("/winds", {{ port: args.port }});
    case "berth": return ask("/berths", {{ port: args.port }});
    default: {last}
  }}
}}
"#
    )
}

const THROWS: &str = "throw new Error(`Unknown tool: ${name}`);";
const PLAIN: &str = "return run(name, args);";

#[test]
fn a_tool_at_whose_name_the_code_gives_up_is_a_fault() {
    for (handler, before, last) in [
        (PLAIN, "", THROWS),
        (PLAIN, "await ready(args);", THROWS),
        (PLAIN, "const page = await ready(args);", "return { content: [{ type: \"text\", text: `Unknown tool: ${name}` }], isError: true };"),
        (PLAIN, "audit.add(name, args);", "return { error: \"no such tool\" };"),
        ("try { return await run(name, args); } catch (error) { log.add(args); return { isError: true, content: [] }; }", "", THROWS),
        // The answer is kept first and given at the end.
        (
            "let answer; try { answer = await run(name, args); answer = short(name, answer); return answer; } finally { log.add(args); }",
            "",
            THROWS,
        ),
        ("return counted(() => { if (isQuiet()) return quietly(() => run(name, args)); return run(name, args); });", "", THROWS),
        ("if (!isOpen(name)) return { error: \"unknown tool\" }; return run(name, args);", "", THROWS),
    ] {
        let (found, open) = script(handler, &switch(before, last));
        assert!(
            found.len() == 1 && found[0].contains("berths") && open == 0,
            "{handler} {before} {last}: {found:?}, {open} open"
        );
        let correct = switch(before, last).replace("\"berth\"", "\"berths\"");
        assert_eq!(script(handler, &correct), (vec![], 0), "{handler} {before} {last}");
    }
}

/// The same, with the answer in a variable: `AFTER` stands between the `switch` and the `return`.
fn kept(last: &str, after: &str) -> String {
    let source = switch("let answer;", &format!("{last} break;"));
    let source = ["tides", "winds", "berths"]
        .iter()
        .fold(source, |source, path| {
            source.replace(
                &format!("return ask(\"/{path}\", {{ port: args.port }});"),
                &format!("answer = await ask(\"/{path}\", {{ port: args.port }}); break;"),
            )
        });
    let end = source.rfind("}\n}").unwrap() + 2;
    format!(
        "{}  {after}\n  return {{ text: answer }};\n}}",
        &source[..end]
    )
}

#[test]
fn an_answer_that_is_kept_first_says_the_same() {
    let unknown = "answer = `Unknown tool: ${name}`;";
    for after in [
        "",
        "answer = short(name, answer);",
        "audit.add(name, args);",
    ] {
        let (found, open) = script(PLAIN, &kept(unknown, after));
        assert!(
            found.len() == 1 && open == 0,
            "{after}: {found:?}, {open} open"
        );
        let correct = kept(unknown, after).replace("\"berth\"", "\"berths\"");
        assert_eq!(script(PLAIN, &correct), (vec![], 0), "{after}");
    }
    for (last, after) in [
        ("answer = await remote.call(name, args);", ""),
        (
            unknown,
            "if (answer.startsWith(\"Unknown\")) answer = await remote.call(name, args);",
        ),
        (unknown, "answer = await plugins.after(name, args, answer);"),
        (
            unknown,
            "const other = await plugins.run(name, args); if (other) return other;",
        ),
    ] {
        let (found, open) = script(PLAIN, &kept(last, after));
        assert!(
            found.is_empty() && open == 1,
            "{last} {after}: {found:?}, {open} open"
        );
    }
}

#[test]
fn a_helper_that_other_code_calls_too_is_no_doubt() {
    let more =
        "export async function weather() { return ask(\"/weather\", { port: \"Calais\" }); }\n";
    let run = switch("", THROWS) + more;
    let (found, open) = script(PLAIN, &run);
    assert!(found.len() == 1 && open == 0, "{found:?}, {open} open");
    // The code of one tool has a second try of its own.
    let run = switch("", THROWS).replace(
        "case \"tides\": return ask(\"/tides\", { port: args.port });",
        "case \"tides\": try { return await ask(\"/tides\", { port: args.port }); } catch { return ask(\"/old\", { port: args.port }); }",
    );
    let (found, open) = script(PLAIN, &run);
    assert!(found.len() == 1 && open == 0, "{found:?}, {open} open");
    // It gets an object that is made of the arguments, from the code of one tool alone.
    let more = "async function find(asked) { const sent = { port: asked.port }; return remote.search(sent); }\n";
    let run = switch("", THROWS).replace("ask(\"/tides\", ", "find(") + more;
    let (found, open) = script(PLAIN, &run);
    assert!(found.len() == 1 && open == 0, "{found:?}, {open} open");
    // The same from the code that runs any other tool.
    let run = switch("", "return find({ port: args.port });") + more;
    let (found, open) = script(PLAIN, &run);
    assert!(found.is_empty() && open == 1, "{found:?}, {open} open");
}

#[test]
fn a_tool_that_something_else_may_run_stays_open() {
    for (handler, before, last) in [
        // The last case hands it on.
        (PLAIN, "", "return remote.call(name, args);"),
        (PLAIN, "", "return remote.call(name, args) ?? \"Unknown tool\";"),
        (PLAIN, "", "{ const answer = await remote.call(name, args); return { text: answer, isError: answer.failed }; }"),
        (PLAIN, "", "{ const answer = await remote.call(name, args); if (answer) return answer; throw new Error(\"Unknown tool\"); }"),
        // Something answers before the `switch`.
        (PLAIN, "const early = await plugins.run(name, args); if (early) return early;", THROWS),
        // The code around it asks somebody else, before, after or instead.
        ("const early = await plugins.run(name, args); if (early) return early; return run(name, args);", "", THROWS),
        ("try { return await run(name, args); } catch { return remote.call(name, args); }", "", THROWS),
        ("return isOurs(name) ? run(name, args) : remote.call(name, args);", "", THROWS),
        ("if (isOurs(name)) return run(name, args); return remote.call(name, args);", "", THROWS),
    ] {
        let (found, open) = script(handler, &switch(before, last));
        assert!(
            found.is_empty() && open == 1,
            "{handler} {before} {last}: {found:?}, {open} open"
        );
    }
}

const SERVER: &str = r#"
from mcp.server import Server
from mcp.types import TextContent, Tool
from .run import run
app = Server("harbour")
PLACE = {"type": "object", "properties": {"port": {"type": "string"}}, "required": ["port"]}
@app.list_tools()
async def list_tools():
    return [
        Tool(name="tides", description="t", inputSchema=PLACE),
        Tool(name="winds", description="w", inputSchema=PLACE),
        Tool(name="berths", description="b", inputSchema=PLACE),
    ]
@app.call_tool()
async def call_tool(name, arguments):
"#;

fn python(handler: &str, run: &str) -> (Vec<String>, usize) {
    let main = format!("{SERVER}    {}\n", handler.replace('\n', "\n    "));
    let found = compared(&[("app/main.py", &main), ("app/run.py", run)]);
    (lines(&found), found.not_compared.len())
}

fn branches(before: &str, last: &str) -> String {
    let (before, last) = (
        before.replace('\n', "\n    "),
        last.replace('\n', "\n        "),
    );
    format!(
        r#"
import httpx
from .page import page
async def ready(args):
    return await page.open(args)
async def ask(path, args):
    return await httpx.post(path, json=args)
async def run(name, args):
    {before}
    if name == "tides":
        return await ask("/tides", {{"port": args["port"]}})
    elif name == "winds":
        return await ask("/winds", {{"port": args["port"]}})
    elif name == "berth":
        return await ask("/berths", {{"port": args["port"]}})
    else:
        {last}
"#
    )
}

const RAISES: &str = "raise ValueError(f\"Unknown tool: {name}\")";
const HANDS_ON: &str = "return await run(name, arguments)";

#[test]
fn the_same_in_python() {
    for (handler, before, last) in [
        (HANDS_ON, "pass", RAISES),
        (HANDS_ON, "await ready(args)", RAISES),
        (HANDS_ON, "pass", "answer = f\"Unknown tool: {name}\"\naudit.add(name, args)\nreturn [TextContent(type=\"text\", text=answer)]"),
        (HANDS_ON, "page = await ready(args)", "return [TextContent(type=\"text\", text=f\"Unknown tool: {name}\")]"),
        ("try:\n    return await run(name, arguments)\nexcept Exception as error:\n    log.add(arguments)\n    return []", "pass", RAISES),
    ] {
        let (found, open) = python(handler, &branches(before, last));
        assert!(
            found.len() == 1 && found[0].contains("berths") && open == 0,
            "{handler} {before} {last}: {found:?}, {open} open"
        );
        let correct = branches(before, last).replace("\"berth\"", "\"berths\"");
        assert_eq!(python(handler, &correct), (vec![], 0), "{handler} {before} {last}");
    }
    for (handler, before, last) in [
        (HANDS_ON, "pass", "return await remote.call(name, args)"),
        (HANDS_ON, "pass", "answer = f\"Unknown tool: {name}\"\nanswer = await plugins.after(name, args, answer)\nreturn answer"),
        (HANDS_ON, "pass", "return await remote.call(name, args) or \"Unknown tool\""),
        (HANDS_ON, "pass", "answer = await remote.call(name, args)\nif answer:\n    return answer\nraise ValueError(\"Unknown tool\")"),
        (HANDS_ON, "early = await plugins.run(name, args)\nif early:\n    return early", RAISES),
        ("early = await plugins.run(name, arguments)\nif early:\n    return early\nreturn await run(name, arguments)", "pass", RAISES),
        ("try:\n    return await run(name, arguments)\nexcept ValueError:\n    return await remote.call(name, arguments)", "pass", RAISES),
        ("return await run(name, arguments) if is_ours(name) else await remote.call(name, arguments)", "pass", RAISES),
    ] {
        let (found, open) = python(handler, &branches(before, last));
        assert!(
            found.is_empty() && open == 1,
            "{handler} {before} {last}: {found:?}, {open} open"
        );
    }
}
