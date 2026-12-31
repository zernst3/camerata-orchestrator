//! A described tool that nothing runs, inside an app that does more: a web route around the chat,
//! and a store that keeps the messages. None of that runs a tool.

use super::compare_ecma::{compared, lines};

/// `kept` is one more part of the message that the store gets; `last` ends the route.
fn chat(kept: &str, last: &str, berths: &str) -> (Vec<String>, usize) {
    chat_with(THROWS, kept, last, berths)
}

const THROWS: &str = "throw new Error(`Unknown tool: ${name}`);";

/// `other` is what the code does with a name it does not know.
fn chat_with(other: &str, kept: &str, last: &str, berths: &str) -> (Vec<String>, usize) {
    let tool = |name: &str| {
        format!(
            r#"{{ type: "function", function: {{ name: "{name}", description: "d", parameters: {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }} }} }}"#
        )
    };
    let source = format!(
        r#"
import OpenAI from "openai";
const client = new OpenAI();
const TOOLS = [{}, {}, {}];
async function run(name, args) {{
  switch (name) {{
    case "tides": return tides.of(args.port.trim());
    case "winds": return winds.of(args.port.trim());
    case "{berths}": return berths.of(args.port.trim());
    default: {other}
  }}
}}
async function turn(messages) {{
  const reply = await client.chat.completions.create({{ model: "m", messages, tools: TOOLS }});
  const message = reply.choices[0].message;
  store.add([message].map((message) => ({{ role: message.role, content: message.content, {kept} }})));
  for (const call of message.tool_calls) {{
    messages.push({{ role: "tool", tool_call_id: call.id, content: await run(call.function.name, JSON.parse(call.function.arguments)) }});
  }}
  return messages;
}}
export async function POST(request) {{
  const user = await signedIn(request);
  if (!user) return Response.json({{ error: "sign in" }});
  const sent = await request.json();
  if (sent.isQuiet) return quietly(user, sent);
  {last}
}}
"#,
        tool("tides"),
        tool("winds"),
        tool("berths")
    );
    let found = compared(&[("src/route.ts", &source)]);
    (lines(&found), found.not_compared.len())
}

const LAST: &str = "return Response.json(await turn(sent.messages));";

#[test]
fn what_ends_before_there_is_a_call_runs_no_tool() {
    let (found, open) = chat("", LAST, "berth");
    assert!(
        found.len() == 1 && found[0].contains("berths") && open == 0,
        "{found:?}, {open} open"
    );
    assert_eq!(chat("", LAST, "berths"), (vec![], 0));
}

#[test]
fn a_message_that_is_kept_with_its_calls_runs_no_tool() {
    for kept in [
        "tool_calls: message.tool_calls",
        "...(message.tool_calls && { tool_calls: message.tool_calls })",
        "...(\"tool_calls\" in message && message.tool_calls && { tool_calls: message.tool_calls })",
        "...(message.tool_calls ? { tool_calls: message.tool_calls } : {})",
    ] {
        let (found, open) = chat(kept, LAST, "berth");
        assert!(found.len() == 1 && open == 0, "{kept}: {found:?}, {open} open");
        assert_eq!(chat(kept, LAST, "berths"), (vec![], 0), "{kept}");
    }
}

#[test]
fn calls_that_go_elsewhere_too_leave_it_open_unless_the_code_gives_up() {
    let kept = "ran: remote.run(message.tool_calls)";
    let (found, open) = chat_with("return null;", kept, LAST, "berth");
    assert!(found.is_empty() && open == 1, "{found:?}, {open} open");
    // Each call fails here, whoever else gets it.
    let (found, open) = chat(kept, LAST, "berth");
    assert!(found.len() == 1 && open == 0, "{found:?}, {open} open");
}
