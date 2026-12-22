//! The limit on the number of steps: loops written by hand and the ones a library runs.

use super::{all, one, one_of, sites, table};

/// A hand-written tool loop in TypeScript, with `head` as the loop's head and `extra` in it.
fn loop_ts(head: &str, extra: &str) -> String {
    format!(
        "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function run(messages, limits) {{\n  let step = 0;\n  let reply;\n  {head} {{\n    {extra}\n    reply = await openai.chat.completions.create({{ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 }});\n    const calls = reply.choices[0].message.tool_calls;\n    if (!calls) return reply;\n    for (const call of calls) messages.push({{ role: \"tool\", tool_call_id: call.id, content: await runTool(call) }});\n  }}\n}}\n"
    )
}

#[test]
fn a_tool_loop_with_no_bound_has_none_and_every_bound_is_read() {
    let cases = [
        (
            "while true",
            loop_ts("while (true)", ""),
            "set:8 / library / none",
        ),
        (
            "for with no condition",
            loop_ts("for (;;)", ""),
            "set:8 / library / none",
        ),
        (
            "until the model stops",
            loop_ts("while (reply?.choices[0].finish_reason !== \"stop\")", ""),
            "set:8 / library / none",
        ),
        (
            "a counted for",
            loop_ts("for (let i = 0; i < 8; i++)", ""),
            "set:8 / library / set:6",
        ),
        (
            "a counted while",
            loop_ts("while (step < MAX_STEPS)", "step++;"),
            "set:8 / library / set:6",
        ),
        (
            "counted and checked inside",
            loop_ts(
                "while (true)",
                "if (++step > 8) throw new Error(\"too many\");",
            ),
            "set:8 / library / set:7",
        ),
        (
            "counted with an equality",
            loop_ts("while (true)", "step += 1; if (step === 8) break;"),
            "set:8 / library / set:7",
        ),
        (
            "the length of the conversation",
            loop_ts("while (messages.length < 40)", ""),
            "set:8 / library / set:6",
        ),
        (
            "a list of rounds",
            loop_ts("for (const round of ROUNDS)", ""),
            "set:8 / library / set:6",
        ),
        (
            "a budget helper",
            loop_ts("while (true)", "budget.spend(1);"),
            "set:8 / library / open",
        ),
        (
            "a deadline",
            loop_ts("while (Date.now() < endsAt)", ""),
            "set:8 / library / open",
        ),
        (
            "a stop signal",
            loop_ts("while (!limits.signal.aborted)", ""),
            "set:8 / library / open",
        ),
        (
            "a person answers each round",
            loop_ts(
                "while (true)",
                "messages.push({ role: \"user\", content: await rl.question(\"> \") });",
            ),
            "set:8 / library / open",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/agent.ts", &cases);
}

/// A loop that calls a model is an agent loop only when it feeds tool results back.
#[test]
fn a_loop_that_is_no_agent_is_never_without_a_step_limit() {
    let cases = [
        (
            "a worker that reads a queue",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function work(queue) {\n  while (true) {\n    const job = await queue.take();\n    await openai.chat.completions.create({ model: \"gpt-4o\", messages: job.messages, max_tokens: 5 });\n  }\n}\n",
            "set:6 / library / n/a",
        ),
        (
            "a worker whose calls may use tools",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function work(queue) {\n  while (true) {\n    const job = await queue.take();\n    await openai.chat.completions.create({ model: \"gpt-4o\", messages: job.messages, tools: TOOLS, max_tokens: 5 });\n  }\n}\n",
            "set:6 / library / open",
        ),
        (
            "one call with tools and no loop",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], tools: TOOLS, max_tokens: 5 });\n",
            "set:3 / library / n/a",
        ),
        (
            "a loop around another function",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nwhile (true) {\n  handlers.push(() => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 }));\n}\n",
            "set:4 / library / n/a",
        ),
    ];
    table("src/worker.ts", &cases);
}

/// The call sits in a helper and the loop in another function of the file.
#[test]
fn a_loop_that_calls_the_model_through_a_helper_is_found() {
    let source = |head: &str| {
        format!("import OpenAI from \"openai\";\nconst openai = new OpenAI();\nasync function think(messages) {{\n  return openai.chat.completions.create({{ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 }});\n}}\nexport async function run(messages) {{\n  {head} {{\n    const reply = await think(messages);\n    if (!reply.choices[0].message.tool_calls) return reply;\n    messages.push(...results(reply).map((r) => ({{ role: \"tool\", content: r }})));\n  }}\n}}\n")
    };
    assert_eq!(
        one("src/agent.ts", &source("while (true)")),
        "set:4 / library / none"
    );
    assert_eq!(
        one("src/agent.ts", &source("for (let i = 0; i < 5; i++)")),
        "set:4 / library / set:7"
    );
}

#[test]
fn a_function_that_calls_itself_is_open() {
    assert_eq!(
        one(
            "src/agent.ts",
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function run(messages) {\n  const reply = await openai.chat.completions.create({ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 });\n  if (!reply.choices[0].message.tool_calls) return reply;\n  return run([...messages, { role: \"tool\", content: \"\" }]);\n}\n"
        ),
        "set:4 / library / open"
    );
}

#[test]
fn python_loops_are_read_the_same_way() {
    let py = |head: &str, extra: &str| {
        format!("import anthropic\nclient = anthropic.Anthropic()\ndef run(messages, user):\n    steps = 0\n    {head}\n        {extra}\n        reply = client.messages.create(model=\"claude-opus-4-1\", max_tokens=5, tools=TOOLS, messages=messages)\n        if reply.stop_reason != \"tool_use\":\n            return reply\n        messages.append({{\"role\": \"user\", \"content\": [{{\"type\": \"tool_result\", \"content\": use(reply)}}]}})\n")
    };
    let cases = [
        ("while True", py("while True:", "pass"), "set:7 / library / none"),
        ("a range", py("for _ in range(8):", "pass"), "set:7 / library / set:5"),
        ("an endless count", py("for _ in itertools.count():", "pass"), "set:7 / library / none"),
        ("counted", py("while steps < 8:", "steps += 1"), "set:7 / library / set:5"),
        ("counted and checked inside", py("while True:", "steps = steps + 1\n        if steps > 8:\n            raise RuntimeError(\"too many\")"), "set:9 / library / set:7"),
        ("the length of the conversation", py("while len(messages) < 40:", "pass"), "set:7 / library / set:5"),
        ("a turn limit in settings", py("while not turn_limit_reached(messages):", "pass"), "set:7 / library / open"),
        ("a person answers each round", py("while True:", "messages.append({\"role\": \"user\", \"content\": input()})"), "set:7 / library / open"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/agent.py", &cases);
}

/// The loops a library runs, with the default each documents.
#[test]
fn a_library_loop_has_its_documented_default() {
    let claude = |options: &str, use_it: &str| {
        format!("import Anthropic from \"@anthropic-ai/sdk\";\nconst client = new Anthropic();\nexport async function run(messages) {{\n  const runner = client.beta.messages.toolRunner({{ model: \"claude-opus-4-1\", max_tokens: 5, tools, messages{options} }});\n  {use_it}\n}}\n")
    };
    let sdk = |options: &str| {
        format!("import {{ generateText, stepCountIs, isLoopFinished, hasToolCall }} from \"ai\";\nimport {{ openai }} from \"@ai-sdk/openai\";\nexport const run = (q) => generateText({{ model: openai(\"gpt-4o\"), prompt: q, tools, maxOutputTokens: 5, timeout: 9{options} }});\n")
    };
    let cases = [
        ("openai's runner stops by itself", "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const run = (messages) => openai.chat.completions.runTools({ model: \"gpt-4o\", max_tokens: 5, messages, tools });\n".to_string(), "set:3 / library / library"),
        ("openai's runner, set", "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const run = (messages) => openai.chat.completions.runTools({ model: \"gpt-4o\", max_tokens: 5, messages, tools }, { maxChatCompletions: 4 });\n".to_string(), "set:3 / library / set:3"),
        ("claude's runner has none", claude("", "return await runner;"), "set:4 / library / none"),
        ("claude's runner, set", claude(", max_iterations: 8", "return await runner;"), "set:4 / library / set:4"),
        ("claude's runner, left early", claude("", "let n = 0; for await (const m of runner) { if (++n > 8) break; }"), "set:4 / library / open"),
        ("claude's runner, read to the end", claude("", "for await (const m of runner) { console.log(m); }"), "set:4 / library / none"),
        ("claude's runner, handed on", claude("", "return watch(runner);"), "set:4 / library / open"),
        ("the ai sdk takes one step", sdk(""), "set:3 / set:3 / library"),
        ("a step count", sdk(", stopWhen: stepCountIs(8)"), "set:3 / set:3 / set:3"),
        ("a step count in a list", sdk(", stopWhen: [hasToolCall(\"done\"), stepCountIs(8)]"), "set:3 / set:3 / set:3"),
        ("the version 4 key", sdk(", maxSteps: 8"), "set:3 / set:3 / set:3"),
        ("a stop that never comes", sdk(", stopWhen: isLoopFinished()"), "set:3 / set:3 / off:3"),
        ("a stop at a tool", sdk(", stopWhen: hasToolCall(\"done\")"), "set:3 / set:3 / open"),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("src/agent.ts", &cases);
}

#[test]
fn claudes_python_runner_is_read() {
    let py = |args: &str, use_it: &str| {
        format!("from anthropic import Anthropic\nclient = Anthropic()\ndef run(messages):\n    runner = client.beta.messages.tool_runner(model=\"claude-opus-4-1\", max_tokens=5, tools=[a], messages=messages{args})\n    {use_it}\n")
    };
    let cases = [
        (
            "none",
            py("", "return runner.until_done()"),
            "set:4 / library / none",
        ),
        (
            "set",
            py(", max_iterations=8", "return runner.until_done()"),
            "set:4 / library / set:4",
        ),
        (
            "turned off",
            py(", max_iterations=None", "return runner.until_done()"),
            "set:4 / library / off:4",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(n, s, w)| (*n, s.as_str(), *w)).collect();
    table("app/agent.py", &cases);
}

/// Two loops in one file, one bounded: only the other is without a limit.
#[test]
fn each_loop_is_judged_alone() {
    let bounded = loop_ts("for (let i = 0; i < 8; i++)", "");
    let open = loop_ts("while (true)", "")
        .replace(
            "import OpenAI from \"openai\";\nconst openai = new OpenAI();\n",
            "",
        )
        .replace("function run", "function other");
    let source = format!("{bounded}{open}");
    let steps: Vec<String> = all("src/agent.ts", &source)
        .iter()
        .map(|l| l.rsplit(" / ").next().unwrap().to_string())
        .collect();
    assert_eq!(steps, ["set:6", "none"]);
}

#[test]
fn the_loops_line_is_on_the_map() {
    let source = loop_ts("while (true)", "");
    let found = sites(&[("src/agent.ts", source.as_str())]);
    let at = found[0].limits.agent_loop.as_ref().unwrap();
    assert_eq!((at.file.as_str(), at.line), ("src/agent.ts", 6));
}

/// A loop written around one body, with the call in it.
fn free_loop(before: &str, head: &str, body: &str) -> String {
    format!("import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function run(messages, job) {{\n  {before}\n  {head} {{\n{body}\n  }}\n}}\n")
}

const ASK: &str = "    const r = await openai.chat.completions.create({ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 });\n    const m = r.choices[0].message;\n    messages.push(m);\n";
const FEED: &str = "    for (const c of m.tool_calls) messages.push({ role: \"tool\", tool_call_id: c.id, content: await use(c) });";
const STOP: &str = "    if (!m.tool_calls) return m.content;\n";

fn steps(source: &str) -> String {
    one("src/agent.ts", source)
        .rsplit(" / ")
        .next()
        .unwrap()
        .to_string()
}

fn wrong(cases: &[(&str, String, &str)]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|(name, source, want)| {
            let got = steps(source);
            let holds = got == *want || (*want == "set" && got.starts_with("set:"));
            (!holds).then(|| format!("{name}: want {want}, got {got}"))
        })
        .collect()
}

/// A loop that something other than the model can end is never reported (review of PR 1746).
#[test]
fn a_loop_that_something_else_can_end_is_open_or_limited() {
    let cases = [
        ("a spend check in each step", free_loop("", "while (true)", &format!("    if (!(await credits.charge(job.userId))) return;\n{ASK}{STOP}{FEED}")), "open"),
        ("a check in a function", free_loop("", "while (true)", &format!("    if (await tooMany(job)) break;\n{ASK}{STOP}{FEED}")), "open"),
        ("a flag of the job", free_loop("", "while (true)", &format!("    if (job.stopped) return;\n{ASK}{STOP}{FEED}")), "open"),
        ("counted down in the head", free_loop("let left = 6;", "while (left--)", &format!("{ASK}{STOP}{FEED}")), "set"),
        ("the last step may use no tool", free_loop("let n = 0;", "while (true)", &format!("    const last = n >= 6;\n    const r = await openai.chat.completions.create({{ model: \"gpt-4o\", messages, tools: TOOLS, tool_choice: last ? \"none\" : \"auto\", max_tokens: 5 }});\n    const m = r.choices[0].message;\n    n++;\n{STOP}{FEED}")), "open"),
        ("an error ends it", free_loop("", "while (true)", &format!("    try {{\n{ASK}{STOP}{FEED}\n    }} catch (e) {{ return null; }}")), "open"),
        ("tokens used", free_loop("", "while (true)", &format!("{ASK}    if (r.usage.total_tokens > 90000) return m.content;\n{STOP}{FEED}")), "open"),
        ("each round is a new job", free_loop("", "while (true)", &format!("    const messages = await jobs.next();\n{ASK}{STOP}{FEED}")), "open"),
        ("a condition of the job", free_loop("", "while (!job.cancelled)", &format!("{ASK}{STOP}{FEED}")), "open"),
    ];
    let wrong = wrong(&cases);
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A second call in the loop that offers no tools: the model cannot ask again.
#[test]
fn a_loop_whose_other_call_has_no_tools_is_open() {
    let source = free_loop("", "while (true)", &format!("{ASK}{FEED}\n    const last = await openai.chat.completions.create({{ model: \"gpt-4o\", messages, max_tokens: 5 }});\n    if (last.choices[0].message.content) return last;"));
    let found = all("src/agent.ts", &source);
    assert!(found.iter().all(|l| !l.ends_with("none")), "{found:?}");
}

/// Endless loops the first version did not see (review of PR 1746).
#[test]
fn an_endless_loop_is_found_behind_what_looks_like_a_limit() {
    let cases = [
        ("text that is collected", free_loop("let text = \"\";", "while (true)", &format!("{ASK}    text += m.content;\n    if (text !== \"\") return text;\n{FEED}")), "none"),
        ("the length of the answer", free_loop("", "while (true)", &format!("{ASK}    if (m.content && m.content.length > 20) return m.content;\n{FEED}")), "none"),
        ("a list built from the answer", free_loop("", "while (true)", &format!("{ASK}    const calls = m.tool_calls ?? [];\n    if (calls.length === 0) return m.content;\n{FEED}")), "none"),
        ("a switch on the reason", free_loop("", "while (true)", &format!("{ASK}    switch (r.choices[0].finish_reason) {{ case \"stop\": return m.content; default: break; }}\n{FEED}")), "none"),
        ("a small function over the answer", free_loop("", "while (true)", &format!("{ASK}    if (!m.tool_calls.some((c) => c.type === \"function\")) return m.content;\n{FEED}")), "none"),
        ("a flag set from the answer", free_loop("let done = false;", "while (!done)", &format!("{ASK}    if (!m.tool_calls) done = true;\n    else {FEED}")), "none"),
        ("the calls go on and the last line returns", free_loop("", "while (true)", &format!("{ASK}    if (m.tool_calls) {{\n{FEED}\n      continue;\n    }}\n    return m.content;")), "none"),
    ];
    let wrong = wrong(&cases);
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The model is asked again inside the loop over its tool calls: that loop is no limit, and the
/// one around it has none.
#[test]
fn a_loop_over_the_tool_calls_is_no_limit_on_the_steps() {
    let source = "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function run(messages) {\n  let r = await ask(messages);\n  while (r.tool_calls) {\n    for (const c of r.tool_calls) {\n      messages.push({ role: \"tool\", tool_call_id: c.id, content: await use(c) });\n      r = await ask(messages);\n    }\n  }\n}\nasync function ask(messages) {\n  return (await openai.chat.completions.create({ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 })).choices[0].message;\n}\n";
    assert_eq!(steps(source), "none");
}

/// A bounded agent inside an endless worker is bounded.
#[test]
fn a_counted_agent_inside_an_endless_worker_is_limited() {
    let source = "from openai import OpenAI\nclient = OpenAI()\ndef work(queue):\n    while True:\n        messages = queue.wait()\n        for _ in range(8):\n            r = client.chat.completions.create(model=\"gpt-4o\", messages=messages, tools=TOOLS, max_tokens=5)\n            if not r.choices[0].message.tool_calls:\n                break\n            messages.append({\"role\": \"tool\", \"content\": use(r)})\n";
    assert_eq!(one("app/worker.py", source), "set:7 / library / set:6");
}

/// The Responses API calls the conversation `input`, and OpenAI's guide keeps it in `input_list`
/// (https://developers.openai.com/api/docs/guides/function-calling).
#[test]
fn the_conversation_may_be_called_input() {
    let ts = "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function run(q) {\n  const input = [{ role: \"user\", content: q }];\n  while (true) {\n    const r = await openai.responses.create({ model: \"gpt-4o\", input, tools: TOOLS, max_output_tokens: 5 });\n    input.push(...r.output);\n    const calls = r.output.filter((o) => o.type === \"function_call\");\n    if (!calls.length) return r.output_text;\n    for (const c of calls) input.push({ type: \"function_call_output\", call_id: c.call_id, output: await use(c) });\n  }\n}\n";
    assert_eq!(steps(ts), "none");
    let py = "from openai import OpenAI\nclient = OpenAI()\ndef run(q):\n    input_list = [{\"role\": \"user\", \"content\": q}]\n    while True:\n        r = client.responses.create(model=\"gpt-4o\", input=input_list, tools=TOOLS, max_output_tokens=5)\n        input_list += r.output\n        calls = [o for o in r.output if o.type == \"function_call\"]\n        if not calls:\n            return r.output_text\n        for c in calls:\n            input_list.append({\"type\": \"function_call_output\", \"call_id\": c.call_id, \"output\": use(c)})\n";
    assert_eq!(one("app/agent.py", py), "set:6 / library / none");
}

/// The call in one file and the loop in another, the most common way to lay out an agent.
#[test]
fn a_loop_in_another_file_is_found_through_its_import() {
    let llm = "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function callModel(messages) {\n  return openai.chat.completions.create({ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 });\n}\n";
    let agent = |import: &str, call: &str, head: &str| {
        format!("{import}\nexport async function run(messages) {{\n  {head} {{\n    const r = await {call}(messages);\n    const m = r.choices[0].message;\n    if (!m.tool_calls) return m.content;\n    for (const c of m.tool_calls) messages.push({{ role: \"tool\", tool_call_id: c.id, content: await use(c) }});\n  }}\n}}\n")
    };
    for (import, call, head, want) in [
        (
            "import { callModel } from \"./llm\";",
            "callModel",
            "while (true)",
            "set:4 / library / none",
        ),
        (
            "import * as llm from \"./llm\";",
            "llm.callModel",
            "while (true)",
            "set:4 / library / none",
        ),
        (
            "import { callModel } from \"@/lib/llm\";",
            "callModel",
            "for (let i = 0; i < 6; i++)",
            "set:4 / library / set:src/lib/agent.ts:3",
        ),
        (
            "import { callModel } from \"./other\";",
            "callModel",
            "while (true)",
            "set:4 / library / n/a",
        ),
    ] {
        let agent = agent(import, call, head);
        assert_eq!(
            one_of(&[
                ("src/lib/llm.ts", llm),
                ("src/lib/agent.ts", agent.as_str())
            ]),
            want,
            "{import} {head}"
        );
    }
    let py_llm = "from openai import OpenAI\nclient = OpenAI()\ndef call_model(messages):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=messages, tools=TOOLS, max_tokens=5)\n";
    let py_agent = "from app.llm import call_model\ndef run(messages):\n    while True:\n        r = call_model(messages)\n        if not r.choices[0].message.tool_calls:\n            return r\n        messages.append({\"role\": \"tool\", \"content\": use(r)})\n";
    assert_eq!(
        one_of(&[("app/llm.py", py_llm), ("app/agent.py", py_agent)]),
        "set:4 / library / none"
    );
    // A method is called on an object, which is not followed: the answer is open, never silent.
    let class = "import OpenAI from \"openai\";\nexport class Llm {\n  client = new OpenAI();\n  async callModel(messages) {\n    return this.client.chat.completions.create({ model: \"gpt-4o\", messages, tools: TOOLS, max_tokens: 5 });\n  }\n}\n";
    let uses = agent(
        "import { Llm } from \"./llm\";",
        "new Llm().callModel",
        "while (true)",
    );
    assert_eq!(
        one_of(&[
            ("src/lib/llm.ts", class),
            ("src/lib/agent.ts", uses.as_str())
        ]),
        "set:5 / library / open"
    );
}
