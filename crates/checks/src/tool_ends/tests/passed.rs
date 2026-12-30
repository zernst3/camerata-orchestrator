//! Functions that are handed over with their arguments, to run in a thread or later.

use super::compare_ecma::compared;

const SOURCE: &str = r#"import asyncio, json
from functools import partial
from openai import OpenAI
TOOLS = [
    {"type": "function", "function": {"name": "add", "description": "b", "parameters": {"type": "object", "properties": {"title": {"type": "string"}}, "required": ["title"]}}},
    {"type": "function", "function": {"name": "drop", "description": "b", "parameters": {"type": "object", "properties": {"ident": {"type": "string"}}, "required": ["ident"]}}},
]
def add(title):
    return store.add(title)
def drop(IDENT):
    return store.drop(IDENT)
HANDLERS = {"add": add, "drop": drop}
def run(name, args):
    if name == "add":
        return add(args["title"])
    elif name == "drop":
        return drop(args["IDENT"])
    return "unknown"
class Runner:
    def step(self, name, args):
        return run(name, args)
async def turn(messages, pool, tasks):
    loop = asyncio.get_running_loop()
    runner = Runner()
    reply = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for call in reply.choices[0].message.tool_calls:
        name = call.function.name
        args = json.loads(call.function.arguments)
        messages.append(CALL)
"#;

#[test]
fn it_runs_with_what_is_given_beside_it() {
    for call in [
        "await asyncio.to_thread(run, name, args)",
        "await asyncio.to_thread(runner.step, name, args)",
        "pool.submit(run, name, args=args).result()",
        "pool.submit(HANDLERS[name], **args).result()",
        "await loop.run_in_executor(None, run, name, args)",
        "await loop.run_in_executor(None, partial(run, name, args))",
    ] {
        let of = |field: &str| {
            let source = SOURCE.replace("CALL", call).replace("IDENT", field);
            let found = compared(&[("a.py", &source)]);
            let open = found.not_compared.len();
            (found.agree, found.differences.len(), open)
        };
        assert_eq!(of("ident"), (2, 0, 0), "{call}");
        assert_eq!(of("id"), (1, 1, 0), "{call}");
    }
}

/// What a list fills is not shown.
#[test]
fn a_list_of_arguments_stays_open() {
    let source = SOURCE.replace("CALL", "pool.submit(run, *parts(call)).result()");
    let found = compared(&[("a.py", &source.replace("IDENT", "id"))]);
    assert_eq!(found.differences.len(), 0);
}

/// The name is one part of the key.
#[test]
fn a_table_may_ask_for_more_than_the_name() {
    let table = "BUILDERS = {(\"add\", None): of_text, (\"drop\", None): of_ident}\n";
    let builders = "def of_text(args):\n    return args[\"title\"]\ndef of_ident(args):\n    return args[\"IDENT\"]\n";
    let run = "def run(name, args):\n    build = BUILDERS.get((name, args.get(\"KIND\")))\n    if build is None:\n        return None\n    return build(args)\n";
    let (before, _) = SOURCE.split_once("def add(title)").unwrap();
    let (_, after) = SOURCE.split_once("class Runner:").unwrap();
    let source = format!("{before}{builders}{table}{run}class Runner:{after}");
    let source = source
        .replace("CALL", "run(name, args)")
        .replace("\"KIND\"", "\"ident\"");
    let of = |field: &str| {
        let found = compared(&[("a.py", &source.replace("IDENT", field))]);
        let open = found.not_compared.len();
        (found.agree, found.differences.len(), open)
    };
    assert_eq!(of("ident"), (2, 0, 0));
    assert_eq!(of("id"), (1, 1, 0));
}
