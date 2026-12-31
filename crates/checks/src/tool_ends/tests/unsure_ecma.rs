//! What JavaScript and TypeScript do with a tool call that the reader does not understand: no
//! difference is claimed then, and the line is named. Each has a twin that stays certain.

use super::compare_ecma::{compared, is_open, looped, silent, with, TOOLS};
use crate::tool_ends::compare::Compared;
use crate::tool_ends::reasons::TOOLS_NOT_SHOWN;

/// `refund_order` is described and `run` names only `get_order`.
#[track_caller]
fn missing_is_open(run: &str) {
    let found = with(run);
    assert!(found.differences.is_empty(), "{run}: {:#?}", found.lines());
    let said = found.lines();
    let line = said.iter().find(|l| l.contains("`refund_order`"));
    let line = line.unwrap_or_else(|| panic!("{run}: nothing said, {said:#?}"));
    assert!(line.starts_with("Can't tell"), "{run}: {line}");
    assert!(line.contains("src/loop.ts:"), "{run}: {line}");
}

#[track_caller]
fn missing_is_certain(run: &str) {
    let found = with(run);
    let tools: Vec<_> = found.differences.iter().map(|d| d.tool.as_str()).collect();
    assert_eq!(tools, ["refund_order"], "{run}: {:#?}", found.lines());
}

/// Nothing is claimed about `get_order`, and it does not count as the same at both ends.
#[track_caller]
fn first_is_open(found: &Compared, part: &str) {
    assert!(found.differences.is_empty(), "{part}: {:#?}", found.lines());
    let said = found.lines();
    let is_said = |l: &String| {
        (is_open(l) || l.starts_with("Worth knowing"))
            && l.contains("`get_order`")
            && l.contains(part)
    };
    assert!(said.iter().any(is_said), "{part}: {said:#?}");
}

const FIRST: &str = "if (name === \"get_order\") return orders.load(args.orderId);";

#[test]
fn code_that_runs_for_every_other_name_may_run_the_missing_one() {
    for rest in [
        "else return refund();",
        "else { refund(args.orderId); }",
        "return refund();",
        "return payments.refund(args.orderId, args.amount);",
        "if (name.startsWith(\"refund\")) return refund();",
        "if (name.startsWith(\"refund\")) return fetch(`/pay/${name.slice(7)}`, { body: JSON.stringify(args) });",
        "if (money.some((t) => t.name === name)) return pay();",
        "if (MONEY.has(name)) return pay(args);",
        "return handlers[camelCase(name)](args);",
        "return registry.run(name);",
        "await queue.add(name, args);",
        "pending.push({ name, args });",
        "return fetch(`https://tools.internal/${name}`);",
        "const url = `https://tools.internal/${name}`; return fetch(url);",
        "const isMoney = name.endsWith(\"_order\"); if (isMoney) return pay();",
        "if (name === \"find_order\" || session.isAdmin) return pay(args);",
        "this.last = args;",
        "const call = { name, args }; worker.postMessage(call);",
        "return remote.handle({ type: \"tool_use\", name, input: args });",
    ] {
        missing_is_open(&format!("{FIRST}\n{rest}"));
    }
    for run in [
        "switch (name) { case \"get_order\": return orders.load(args.orderId); default: return refund(); }",
        "switch (name) { case \"get_order\": orders.load(args.orderId); break; default: refund(args.orderId); }",
        "const handlers = { get_order: (a) => orders.load(a.orderId) }; return (handlers[name] ?? fallback)(args);",
        "const handlers = { get_order: (a) => orders.load(a.orderId) }; let handler = handlers[name]; if (!handler) handler = fallback; return handler(args);",
        "return name === \"get_order\" ? orders.load(args.orderId) : refund();",
        "if (name !== \"get_order\") { return refund(); }\nreturn orders.load(args.orderId);",
        "if (name === \"get_order\" || session.isAdmin) return pay(args.orderId);",
    ] {
        missing_is_open(run);
    }
}

#[test]
fn code_for_every_other_name_that_only_says_so_runs_nothing() {
    for rest in [
        "",
        "else throw new Error(`unknown tool ${name}`);",
        "return { error: `unknown tool ${name}` };",
        "console.warn(\"unknown\", name, args); return \"unknown tool\";",
        "logger.error({ name, args }, \"unknown tool\"); throw new UnknownTool(name);",
        "if (!(name in orders)) throw new Error(name);",
        "return JSON.stringify({ error: \"unknown\", name });",
        "return [{ type: \"text\", text: \"unknown tool: \" + name }];",
    ] {
        missing_is_certain(&format!("{FIRST}\n{rest}"));
    }
    for run in [
        "console.log(name, args);\nswitch (name) { case \"get_order\": return orders.load(args.orderId); default: throw new Error(name); }",
        "if (![\"get_order\"].includes(name)) return \"unknown\";\nreturn orders.load(args.orderId);",
        "const known = new Set([\"get_order\"]); if (!known.has(name)) throw new Error(name);\nreturn orders.load(args.orderId);",
        "const isFirst = name === \"get_order\"; if (isFirst) return orders.load(args.orderId);",
        "const handlers = { get_order: (a) => orders.load(a.orderId) }; const handler = handlers[name]; if (!handler) return { error: name }; return handler(args);",
        "if (name !== \"get_order\") return { error: \"unknown\" };\nreturn orders.load(args.orderId);",
    ] {
        missing_is_certain(run);
    }
}

#[test]
fn keys_the_app_adds_and_does_not_show_leave_the_fields_open() {
    for add in [
        "const full = { ...args, ...session };",
        "const full = Object.assign(args, session);",
        "Object.assign(args, session); const full = args;",
        "for (const key of KEYS) args[key] = session[key]; const full = args;",
        "for (const key of KEYS) args[key] ??= 1; const full = args;",
        "let full = args; if (session.old) full = upgrade(session);",
        "const full = enrich(args, session);",
        "sign(args, session); const full = args;",
    ] {
        let run = format!(
            "{add}\nswitch (name) {{ case \"get_order\": return orders.load(full.userId.trim()); case \"refund_order\": return pay(1); }}"
        );
        let more =
            "\nfunction sign(data, session) { for (const k in session) data[k] = session[k]; }\n";
        let files = [
            ("src/tools.ts", TOOLS),
            ("src/loop.ts", &*(looped(&run) + more)),
        ];
        first_is_open(&compared(&files), "src/loop.ts:");
    }
}

#[test]
fn a_method_of_the_arguments_is_no_field() {
    let run = |ask: &str| {
        format!(
            "const both = args.orderId.length + args.amount;\nif (name === \"get_order\") {{ if ({ask}) save({{ note: args.note }}); return orders.load(args.orderId); }}\nif (name === \"refund_order\") return pay(args.orderId, args.amount);"
        )
    };
    silent(&with(&run("args.hasOwnProperty(\"note\")")), 2);
    silent(&with(&run("Object.hasOwn(args, \"note\")")), 2);
    silent(&with(&run("\"note\" in args")), 2);
    // Every described field has its place, so the text hides none with another name.
    silent(&with(&run("args.toString()")), 2);
    let renamed = run("args.toString()").replace("orders.load(args.orderId)", "orders.load(1)");
    first_is_open(
        &with(
            &renamed
                .replace("args.orderId, ", "")
                .replace("args.orderId.length", "1"),
        ),
        "src/loop.ts:",
    );
}

const BESIDE: &str = r#"
export const tools = [{
  name: "get_order",
  input_schema: { type: "object", properties: { orderId: { type: "string" } }, required: ["orderId"] },
  handler: HANDLER,
}];
"#;

fn beside(handler: &str, call: &str) -> Compared {
    let tools = BESIDE.replace("HANDLER", handler);
    let looped = looped(&format!(
        "const tool = tools.find((t) => t.name === name);\nif (!tool) throw new Error(name);\nreturn {call};"
    ));
    compared(&[("src/tools.ts", &tools), ("src/loop.ts", &looped)])
}

#[test]
fn only_a_call_shows_which_parameter_is_the_arguments() {
    let certain = |handler: &str, call: &str| {
        let found = beside(handler, call);
        assert_eq!(
            found.differences.len(),
            1,
            "{handler}: {:#?}",
            found.lines()
        );
    };
    certain(
        "async (args) => orders.load(args.id.trim())",
        "tool.handler(args)",
    );
    certain("async ({ id }) => orders.load(id)", "tool.handler(args)");
    certain(
        "async (ctx, args) => ctx.load(args.id)",
        "tool.handler(session, args)",
    );
    silent(
        &beside(
            "async (args) => orders.load(args.orderId)",
            "tool.handler(args)",
        ),
        1,
    );
    silent(
        &beside(
            "async (data, ctx) => ctx.load(data.orderId)",
            "tool.handler(args, session)",
        ),
        1,
    );
    // The arguments stand inside another object, or a call gives them to what comes back.
    for (handler, call) in [
        (
            "async ({ data, user }) => orders.load(data.orderId, user.id)",
            "tool.handler({ data: args, user: session })",
        ),
        (
            "({ db }) => async ({ orderId }) => db.load(orderId)",
            "tool.handler(session)(args)",
        ),
        ("async ({ id }) => orders.load(id)", "start(tool, args)"),
    ] {
        first_is_open(&beside(handler, call), "src/");
    }
}

#[test]
fn a_part_that_is_not_read_never_agrees() {
    for handler in [
        "withRetry(async (args) => orders.load(args.orderId))",
        "orders.load",
        "loadOrder.bind(orders)",
    ] {
        let run = format!(
            "const handlers = {{ get_order: {handler}, refund_order: (a) => pay(a.orderId, a.amount) }};\nreturn handlers[name](args);"
        );
        let found = with(&run);
        assert_eq!(found.agree, 1, "{handler}");
        first_is_open(&found, "src/loop.ts:");
    }
    // The arguments go to a service as they are.
    let found = with(
        "if (name === \"get_order\") return api.post(\"/orders\", args);\nif (name === \"refund_order\") return pay(args.orderId, args.amount);",
    );
    assert_eq!(found.agree, 1);
    first_is_open(&found, "src/loop.ts:");
}

#[test]
fn a_field_the_model_must_give_and_nobody_reads_is_said() {
    let run = |load: &str| {
        format!(
            "if (name === \"get_order\") {{ {load} }}\nif (name === \"refund_order\") return pay(args.orderId, args.amount);"
        )
    };
    for load in ["return orders.list(args.id ?? 10);", "return orders.all();"] {
        let found = with(&run(load));
        assert_eq!(found.agree, 1, "{load}");
        first_is_open(&found, "`orderId`");
    }
    // Without `id` it always gives up, and the model never gives one.
    let always = "if (!args.id) return { error: \"id is required\" }; return orders.load(args.id);";
    assert_eq!(with(&run(always)).differences.len(), 1);
    // One it may leave out is no end of its own.
    silent(&with(&run("return orders.load(args.orderId);")), 2);
}

#[test]
fn a_difference_of_spelling_only_is_held_for_a_person() {
    let run = "if (name === \"getOrder\") return orders.load(args.orderId);\nif (name === \"refund_order\") return pay(args.order_id, args.amount);";
    let found = with(run);
    assert!(found.differences.is_empty(), "{:#?}", found.lines());
    let held: Vec<_> = found.held.iter().map(|d| d.tool.as_str()).collect();
    assert_eq!(held, ["get_order", "refund_order"]);
    for line in &found.lines()[..2] {
        assert!(line.starts_with("For a person to decide:"), "{line}");
    }
}

#[test]
fn a_tool_of_the_provider_that_runs_in_the_app_needs_code() {
    let tools = |entry: &str| {
        TOOLS.replace(
            "export const tools = [",
            &format!("export const tools = [\n  {entry},"),
        )
    };
    let run = "if (name === \"get_order\") return orders.load(args.orderId);\nif (name === \"refund_order\") return pay(args.orderId, args.amount);";
    let with = |entry: &str, run: &str| {
        compared(&[
            ("src/tools.ts", &tools(entry)),
            ("src/loop.ts", &looped(run)),
        ])
    };
    let names = |found: &Compared| {
        let names = found.differences.iter().map(|d| d.tool.clone());
        names.collect::<Vec<_>>()
    };
    let bash = "{ type: \"bash_20250124\", name: \"bash\" }";
    assert_eq!(names(&with(bash, run)), ["bash"]);
    let more = format!("{run}\nif (name === \"bash\") return shell(args.command);");
    silent(&with(bash, &more), 3);
    silent(
        &with(
            "{ type: \"web_search_20260209\", name: \"web_search\" }",
            run,
        ),
        2,
    );
    // One nobody knows yet may run anywhere.
    let found = with("{ type: \"paint_20270101\", name: \"paint\" }", run);
    assert!(found.differences.is_empty());
    assert!(found.lines()[0].contains("`paint`"), "{:#?}", found.lines());
    let found = with("{ type: \"computer_toolset_20260801\" }", run);
    assert!(
        found.lines()[0].contains("computer_toolset_20260801"),
        "{:#?}",
        found.lines()
    );
}

const SHOP: &str = r#"
const tools = [
  { name: "search", input_schema: { type: "object", properties: { query: { type: "string" } }, required: ["query"] } },
  { name: "open_page", input_schema: { type: "object", properties: { url: { type: "string" } }, required: ["url"] } },
];
export async function answer(messages) {
  const response = await client.messages.create({ messages, tools });
  for (const b of response.content) {
    if (b.type !== "tool_use") continue;
    if (b.name === "search") await find(b.input.query.trim());
    if (b.name === "open_page") await open(b.input.url.trim());
  }
}
"#;

#[test]
fn a_service_is_held_against_its_own_code() {
    let help = SHOP.replace(
        "if (b.name === \"search\") await find(b.input.query.trim());",
        "",
    );
    let found = compared(&[("shop/a.ts", SHOP), ("help/a.ts", &help)]);
    assert_eq!(
        found.lines(),
        ["`search` is described in help/a.ts:3 and nothing runs it. help/a.ts:11 runs another tool of its list."]
    );
    // One that runs whatever the name says is no business of the other.
    let any = SHOP.replace("const tools = [", "const old = [").replace(
        "if (b.name === \"open_page\") await open(b.input.url.trim())",
        "await registry[b.name](b.input)",
    );
    let found = compared(&[("shop/a.ts", &any), ("help/a.ts", &help)]);
    assert_eq!(found.differences.len(), 1, "{:#?}", found.lines());
    // Unless one takes something from the other.
    let joined = format!("import {{ answer as first }} from \"../shop/a\";\n{help}");
    let found = compared(&[("shop/a.ts", &any), ("help/a.ts", &joined)]);
    assert!(found.differences.is_empty(), "{:#?}", found.lines());
    let mut lines = found.lines().into_iter();
    // The other one runs it and reads the field it has.
    assert!(!lines.any(|l| l.contains("`search`")));
}

#[test]
fn a_list_or_a_library_that_is_not_read_is_named() {
    for (source, part) in [
        ("import { generateText } from \"ai\";\nexport const a = (p) => generateText({ prompt: p, tools: { now: make() } });", "a tool that the code does not show"),
        ("import { ToolNode } from \"@langchain/langgraph/prebuilt\";\nnew ToolNode(all);", "`@langchain/langgraph`"),
        ("import { Server } from \"@modelcontextprotocol/sdk/server/index.js\";\nnew Server({}).setRequestHandler(CallToolRequestSchema, run);", "the code a server runs its tools with"),
        ("import { GoogleGenAI } from \"@google/genai\";\nnew GoogleGenAI({}).models.generateContent({ config: { tools: [now] } });", "`@google/genai`"),
        ("import { runAgent } from \"brand-new-agents\";\nrunAgent({ tools: [now] });", "`brand-new-agents`"),
        ("import Anthropic from \"@anthropic-ai/sdk\";\nimport list from \"./tools.json\";\nnew Anthropic().messages.create({ tools: list.map(convert) });", "list of tools"),
    ] {
        let found = compared(&[("src/a.ts", source)]);
        let said = found.lines();
        assert_eq!(said.len(), 1, "{part}: {said:#?}");
        assert!(said[0].contains(part) && said[0].contains("src/a.ts:"), "{said:#?}");
    }
    let own = "import OpenAI from \"openai\";\nimport { z } from \"zod\";\nexport const a = 1;";
    assert_eq!(compared(&[("src/a.ts", own)]).lines(), [""; 0]);
}

#[test]
fn a_tool_that_stands_in_no_list_is_said() {
    let source = SHOP
        .replace("const tools = [", "const tools = Object.values({")
        .replace("\n];", "\n});")
        .replace("{ name: \"search\"", "a: { name: \"search\"")
        .replace("{ name: \"open_page\"", "b: { name: \"open_page\"");
    silent(&compared(&[("a.ts", &source)]), 2);
    let wrong = source.replace("b.name === \"search\"", "b.name === \"find\"");
    let found = compared(&[("a.ts", &wrong)]);
    assert!(
        found.lines().iter().any(|l| l.contains("`search`")),
        "{:#?}",
        found.lines()
    );
}

#[test]
fn a_custom_tool_of_openai_is_read() {
    let source = |name: &str| {
        format!(
            r#"
const tools = [{{ type: "custom", name: "run_sql", description: "Runs a query" }}, {{ type: "custom", name: "run_js", format: {{ type: "text" }} }}];
export async function answer(input) {{
  const response = await client.responses.create({{ input, tools }});
  for (const item of response.output) {{
    if (item.type !== "custom_tool_call") continue;
    if (item.name === "{name}") sql(item.input);
    if (item.name === "run_js") js(item.input);
  }}
}}"#
        )
    };
    let found = compared(&[("a.ts", &source("execute_sql"))]);
    assert_eq!(found.differences.len(), 1, "{:#?}", found.lines());
    let found = compared(&[("a.ts", &source("run_sql"))]);
    assert!(found.differences.is_empty(), "{:#?}", found.lines());
}

#[test]
fn a_helper_for_any_schema_is_read() {
    let source = |name: &str| {
        format!(
            r#"
import {{ standardFunction }} from "openai/helpers/standard-schema";
import {{ z }} from "zod";
const tools = [
  standardFunction({{ name: "get_order", parameters: z.object({{ id: z.string() }}) }}),
  standardFunction({{ name: "cancel_order", parameters: z.object({{ id: z.string() }}).omit({{ id: true }}) }}),
];
export async function answer(message) {{
  for (const call of message.tool_calls) {{
    const args = JSON.parse(call.function.arguments);
    if (call.function.name === "get_order") await load(args.id);
    if (call.function.name === "{name}") await cancel();
  }}
}}"#
        )
    };
    silent(&compared(&[("a.ts", &source("cancel_order"))]), 2);
    let found = compared(&[("a.ts", &source("delete_order"))]);
    assert_eq!(found.differences.len(), 1, "{:#?}", found.lines());
}

#[test]
fn an_object_that_runs_the_tool_is_followed_into_its_class() {
    let run = |field: &str| {
        format!(
            "class Load {{ run(args) {{ return orders.load(args.{field}); }} }}\nclass Pay {{ run(args) {{ return pay(args.orderId, args.amount); }} }}\nconst all = {{ get_order: new Load(), refund_order: new Pay() }};\nreturn all[name].run(args);"
        )
    };
    silent(&with(&run("orderId")), 2);
    assert_eq!(with(&run("id")).differences.len(), 1);
}

#[test]
fn a_file_that_is_damaged_leaves_what_it_holds_open() {
    let found = compared(&[
        ("src/tools.ts", TOOLS),
        ("src/orders.ts", "export function load(args) { return find(args.id;;; }} (("),
        (
            "src/loop.ts",
            &format!(
                "import {{ load }} from \"./orders\";\n{}",
                looped("if (name === \"get_order\") return load(args);\nif (name === \"refund_order\") return pay(args.orderId, args.amount);")
            ),
        ),
    ]);
    first_is_open(&found, "src/orders.ts:1");
}

#[test]
fn an_entry_of_a_list_that_is_no_tool_the_reader_knows_is_named() {
    let named = |list: &str| {
        let source = format!(
            "import Anthropic from \"@anthropic-ai/sdk\";\nimport {{ makeTool, OTHERS }} from \"./made\";\nconst client = new Anthropic();\nconst own = {{ name: \"get_order\", input_schema: {{ type: \"object\", properties: {{}} }} }};\nexport const ask = (messages) => client.messages.create({{ messages, tools: {list} }});"
        );
        let found = compared(&[("a.ts", source.as_str())]);
        found
            .not_read
            .iter()
            .any(|one| one.reason == TOOLS_NOT_SHOWN)
    };
    assert!(!named("[own]") && !named("undefined"));
    for list in [
        "[makeTool(\"a\")]",
        "[own, makeTool(\"a\")]",
        "[own, ...OTHERS]",
        "OTHERS",
    ] {
        assert!(named(list), "{list}");
    }
}

#[test]
fn a_text_made_from_the_arguments_is_followed_to_where_it_goes() {
    let run = |then: &str| {
        with(&format!(
            "const label = `Order ${{JSON.stringify(args)}}`;\n{then}\nif (name === \"get_order\") return orders.load(args.orderId);\nif (name === \"refund_order\") return pay(args.orderId, args.amount);"
        ))
    };
    // Whoever gets it and gives nothing back takes no field out of it.
    for then in ["console.log(label);", "post(label);", "post(label.trim());"] {
        silent(&run(then), 2);
    }
    for then in [
        "const sent = post(label);",
        "[args].forEach(post);",
        "const all = [args]; post(all[0]);",
    ] {
        first_is_open(&run(then), "src/loop.ts:");
    }
}

#[test]
fn an_old_field_read_only_where_the_described_one_is_missing_is_no_difference() {
    let first = |body: &str| {
        with(&format!(
            "if (name === \"get_order\") {{ {body} }}\nif (name === \"refund_order\") return pay(args.orderId, args.amount);"
        ))
    };
    for read in [
        "return orders.load(args.orderId ?? args.id);",
        "return orders.load(args.orderId || args.id.trim());",
        "return orders.load(args.orderId ? args.orderId : args.id.trim());",
        "return orders.load(!args.orderId ? args.id.trim() : args.orderId);",
        "return orders.load(\"orderId\" in args ? args.orderId : args.id.trim());",
        "if (args.orderId) return orders.load(args.orderId); else return orders.load(args.id.trim());",
        "if (args.orderId != null) { return orders.load(args.orderId); } return orders.load(args.id.trim());",
        "let key = args.orderId; if (!key) key = args.id.trim(); return orders.load(key);",
        "let key = args.orderId; if (key === undefined) { key = args.id.trim(); } return orders.load(key);",
    ] {
        silent(&first(read), 2);
        // The field that is asked for is not described either.
        let wrong = read.replace("orderId", "order");
        let found = first(&wrong);
        assert!(!found.lines().is_empty() && found.agree < 2, "{wrong}");
    }
    for read in [
        "return orders.load(args.orderId ? args.id.trim() : null);",
        "return args.orderId === \"last\" ? orders.last() : orders.load(args.id.trim());",
        "if (args.orderId) log(args.orderId); return orders.load(args.id.trim());",
        "return orders.load(args.orderId ?? args.id.trim(), args.id.trim());",
    ] {
        let found = first(read);
        assert_eq!(found.differences.len(), 1, "{read}: {:#?}", found.lines());
    }
}

/// `is_damaged`: the description may have a field in the part that was not read.
#[test]
fn a_damaged_file_leaves_the_descriptions_in_it_open() {
    let tools = |bad: &str| TOOLS.replace("properties: {", &format!("properties: {{ {bad}"));
    let run = "if (name === \"get_order\") return orders.load(args.orderId, args.reason.trim());\nif (name === \"refund_order\") return pay(args.orderId, args.amount, args.reason.trim());";
    let found =
        |bad: &str| compared(&[("src/tools.ts", &tools(bad)), ("src/loop.ts", &looped(run))]);
    assert_eq!(found("").differences.len(), 2);
    let found = found("@@@ reason: { type: \"string\" }, ");
    first_is_open(
        &found,
        "a part of the file that describes it could not be read",
    );
}
