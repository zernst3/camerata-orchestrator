//! Apps that make a turn with a model in a form of their own: functions that are held by an object
//! or a class, tool calls kept in the app's own shape, a table of objects, a person who is asked
//! first. Each app has the correct code first, then a fault, then one that must stay open.

use super::compare_ecma::compared;

type App = &'static [(&'static str, &'static str)];

/// How many tools differ for certain, are open, and agree, with each `old` replaced by `new`.
fn counted(app: App, changes: &[(&str, &str)]) -> (usize, usize, usize) {
    let mut files: Vec<(&str, String)> = app
        .iter()
        .map(|(path, source)| (*path, (*source).to_string()))
        .collect();
    for (old, new) in changes {
        assert!(files.iter().any(|(_, s)| s.contains(old)), "{old}");
        for (_, source) in &mut files {
            *source = source.replace(old, new);
        }
    }
    let files: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let found = compared(&files);
    let open = found.held.len() + found.not_compared.len();
    (found.differences.len(), open, found.agree)
}

/// The code of `find_ship` reads another field than the model is told.
const FAULT: (&str, &str) = ("HARBOUR", "port");
const RIGHT: (&str, &str) = ("HARBOUR", "harbour");

const REGISTRY_PY: App = &[
    (
        "chat.py",
        r#"
from openai import AsyncOpenAI
from . import ships
from .registry import definitions, execute

client = AsyncOpenAI()


async def answer(messages, ctx):
    while True:
        reply = await client.chat.completions.create(model="m", messages=messages, tools=definitions())
        message = reply.choices[0].message
        if not message.tool_calls:
            return message.content
        messages.append(message.model_dump())
        for call in message.tool_calls:
            result = await execute(call.function.name, call.function.arguments, ctx)
            messages.append({"role": "tool", "tool_call_id": call.id, "content": result})
"#,
    ),
    (
        "registry.py",
        r#"
import json
from dataclasses import dataclass
from typing import Any, Awaitable, Callable


@dataclass
class ToolSpec:
    name: str
    description: str
    parameters: dict
    handler: Callable[..., Awaitable[Any]]
    needs_login: bool = False


_TOOLS: dict[str, ToolSpec] = {}


def register(spec: ToolSpec) -> None:
    if spec.name in _TOOLS:
        raise ValueError(f"duplicate tool {spec.name}")
    _TOOLS[spec.name] = spec


def definitions() -> list[dict]:
    return [
        {"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.parameters}}
        for t in _TOOLS.values()
    ]


async def execute(name: str, arguments: Any, ctx) -> str:
    spec = _TOOLS.get(name)
    if spec is None:
        return json.dumps({"error": f"unknown tool {name}"})
    if isinstance(arguments, str):
        try:
            arguments = json.loads(arguments or "{}")
        except json.JSONDecodeError:
            return json.dumps({"error": "bad arguments"})
    if not isinstance(arguments, dict):
        return json.dumps({"error": "arguments must be an object"})
    try:
        result = await spec.handler(ctx, arguments)
    except Exception as exc:
        return json.dumps({"error": str(exc)})
    return json.dumps(result)
"#,
    ),
    (
        "ships.py",
        r#"
from .registry import ToolSpec, register


async def _find_ship(ctx, args):
    port = args["harbour"]
    return await ctx.db.find(port, args.get("limit", 10))


async def _book_berth(ctx, args):
    return await ctx.db.book(args["ship_id"], args["nights"])


register(ToolSpec(
    name="find_ship",
    description="Find a ship.",
    parameters={"type": "object", "properties": {"HARBOUR": {"type": "string"}, "limit": {"type": "integer"}}, "required": ["HARBOUR"]},
    handler=_find_ship,
))
register(ToolSpec(
    name="book_berth",
    description="Book a berth.",
    parameters={"type": "object", "properties": {"ship_id": {"type": "string"}, "nights": {"type": "integer"}}, "required": ["ship_id", "nights"]},
    handler=_book_berth,
))
"#,
    ),
];

const OWN_CALL_PY: App = &[
    (
        "agent.py",
        r#"
import json

from .llm import ask

TOOLS = [
    {"type": "function", "function": {"name": "find_ship", "description": "f", "parameters": {"type": "object", "properties": {"HARBOUR": {"type": "string"}}, "required": ["HARBOUR"]}}},
    {"type": "function", "function": {"name": "book_berth", "description": "b", "parameters": {"type": "object", "properties": {"ship_id": {"type": "string"}, "nights": {"type": "integer"}}, "required": ["ship_id", "nights"]}}},
]


def run_tool(name, args):
    if name == "find_ship":
        return find(args["harbour"])
    if name == "book_berth":
        return book(args["ship_id"], args["nights"])
    return {"error": f"unknown tool {name}"}


def chat(messages):
    for _ in range(8):
        turn = ask(messages, TOOLS)
        if not turn.wanted:
            return turn.text
        for call in turn.wanted:
            result = run_tool(call.tool, call.params)
            messages.append({"role": "tool", "tool_call_id": call.id, "content": json.dumps(result)})
"#,
    ),
    (
        "llm.py",
        r#"
import json
from dataclasses import dataclass, field

import anthropic
from openai import OpenAI


@dataclass
class Wanted:
    id: str
    tool: str
    params: dict


@dataclass
class Turn:
    text: str
    wanted: list[Wanted] = field(default_factory=list)


def _ask_openai(messages, tools) -> Turn:
    reply = OpenAI().chat.completions.create(model="m", messages=messages, tools=tools)
    message = reply.choices[0].message
    wanted = [Wanted(id=c.id, tool=c.function.name, params=json.loads(c.function.arguments or "{}")) for c in message.tool_calls or []]
    return Turn(text=message.content or "", wanted=wanted)


def _ask_anthropic(messages, tools) -> Turn:
    reply = anthropic.Anthropic().messages.create(model="m", max_tokens=1000, messages=messages, tools=[
        {"name": t["function"]["name"], "description": t["function"]["description"], "input_schema": t["function"]["parameters"]} for t in tools])
    turn = Turn(text="")
    for block in reply.content:
        if block.type == "text":
            turn.text += block.text
        elif block.type == "tool_use":
            turn.wanted.append(Wanted(id=block.id, tool=block.name, params=block.input))
    return turn


def ask(messages, tools) -> Turn:
    errors = []
    for provider in (_ask_openai, _ask_anthropic):
        try:
            return provider(messages, tools)
        except Exception as exc:
            errors.append(str(exc))
    raise RuntimeError("; ".join(errors))
"#,
    ),
];

const OWN_CALL_TS: App = &[
    (
        "agent.ts",
        r#"
import { ask } from "./llm";

const TOOLS = [
  { type: "function", function: { name: "find_ship", description: "f", parameters: { type: "object", properties: { HARBOUR: { type: "string" } }, required: ["HARBOUR"] } } },
  { type: "function", function: { name: "book_berth", description: "b", parameters: { type: "object", properties: { shipId: { type: "string" }, nights: { type: "number" } }, required: ["shipId", "nights"] } } },
];

async function runTool(name: string, args: Record<string, any>) {
  switch (name) {
    case "find_ship": return find(args.harbour.trim());
    case "book_berth": return book(args.shipId.trim(), args.nights);
    default: return { error: `unknown tool ${name}` };
  }
}

export async function chat(messages: any[]) {
  for (let i = 0; i < 8; i++) {
    const turn = await ask(messages, TOOLS);
    if (turn.wanted.length === 0) return turn.text;
    for (const call of turn.wanted) {
      const result = await runTool(call.tool, call.params);
      messages.push({ role: "tool", tool_call_id: call.id, content: JSON.stringify(result) });
    }
  }
}
"#,
    ),
    (
        "llm.ts",
        r#"
import Anthropic from "@anthropic-ai/sdk";
import OpenAI from "openai";

export interface Wanted { id: string; tool: string; params: Record<string, any> }
export interface Turn { text: string; wanted: Wanted[] }

async function askOpenAI(messages: any[], tools: any[]): Promise<Turn> {
  const reply = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  const message = reply.choices[0].message;
  const wanted = (message.tool_calls ?? []).map((c) => ({ id: c.id, tool: c.function.name, params: JSON.parse(c.function.arguments || "{}") }));
  return { text: message.content ?? "", wanted };
}

async function askAnthropic(messages: any[], tools: any[]): Promise<Turn> {
  const reply = await new Anthropic().messages.create({
    model: "m", max_tokens: 1000, messages,
    tools: tools.map((t) => ({ name: t.function.name, description: t.function.description, input_schema: t.function.parameters })),
  });
  const wanted: Wanted[] = [];
  let text = "";
  for (const block of reply.content) {
    if (block.type === "text") text += block.text;
    else if (block.type === "tool_use") wanted.push({ id: block.id, tool: block.name, params: block.input as Record<string, any> });
  }
  return { text, wanted };
}

export async function ask(messages: any[], tools: any[]): Promise<Turn> {
  const errors: string[] = [];
  for (const provider of [askOpenAI, askAnthropic]) {
    try {
      return await provider(messages, tools);
    } catch (error) {
      errors.push(String(error));
    }
  }
  throw new Error(errors.join("; "));
}
"#,
    ),
];

const HELD_PY: App = &[
    (
        "agent.py",
        r#"
import json
from dataclasses import dataclass
from typing import Any, Callable

from openai import OpenAI

READING = {"find_ship", "list_ships"}


@dataclass
class Context:
    client: Any
    build_tools: Callable[[], list]
    run_tool: Callable[[str, dict], Any]


class Agent:
    def __init__(self, build_tools, run_tool):
        self.ctx = Context(client=OpenAI(), build_tools=build_tools, run_tool=run_tool)

    def run(self, messages):
        ctx = self.ctx
        while True:
            reply = ctx.client.chat.completions.create(model="m", messages=messages, tools=ctx.build_tools())
            calls = reply.choices[0].message.tool_calls or []
            if not calls:
                return reply.choices[0].message.content
            reads = [c for c in calls if c.function.name in READING]
            writes = [c for c in calls if c.function.name not in READING]
            for call in reads + writes:
                result = ctx.run_tool(call.function.name, json.loads(call.function.arguments))
                messages.append({"role": "tool", "tool_call_id": call.id, "content": json.dumps(result)})
"#,
    ),
    (
        "main.py",
        r#"
from .agent import Agent
from .tools import build_tools, run_tool

agent = Agent(build_tools, run_tool)
"#,
    ),
    (
        "tools.py",
        r#"
def build_tools():
    return [
        {"type": "function", "function": {"name": "find_ship", "description": "f", "parameters": {"type": "object", "properties": {"HARBOUR": {"type": "string"}}, "required": ["HARBOUR"]}}},
        {"type": "function", "function": {"name": "book_berth", "description": "b", "parameters": {"type": "object", "properties": {"ship_id": {"type": "string"}, "nights": {"type": "integer"}}, "required": ["ship_id", "nights"]}}},
    ]


def run_tool(name, args):
    if name == "find_ship":
        return find(args["harbour"])
    if name == "book_berth":
        return book(args["ship_id"], args["nights"])
    return {"error": "unknown tool"}
"#,
    ),
];

const HELD_TS: App = &[
    (
        "agent.ts",
        r#"
import OpenAI from "openai";
import { loop, type Context } from "./loop";

export interface AgentOptions {
  buildTools: () => any[];
  runTool: (name: string, args: Record<string, any>) => Promise<string>;
}

export class Agent {
  private client = new OpenAI();
  private buildTools: AgentOptions["buildTools"];
  private runTool: AgentOptions["runTool"];
  constructor(options: AgentOptions) {
    this.buildTools = options.buildTools;
    this.runTool = options.runTool;
  }
  async run(messages: any[]) {
    const ctx: Context = { client: this.client, buildTools: this.buildTools, runTool: this.runTool };
    return loop(ctx, messages);
  }
}
"#,
    ),
    (
        "loop.ts",
        r#"
import OpenAI from "openai";
import type { Tool } from "./tools";

export interface Context {
  client: OpenAI;
  buildTools: () => any[];
  runTool: (name: string, args: Record<string, any>) => Promise<string>;
}

const READING = new Set(["find_ship", "list_ships"]);

export async function loop(ctx: Context, messages: any[]) {
  while (true) {
    const reply = await ctx.client.chat.completions.create({ model: "m", messages, tools: ctx.buildTools() });
    const calls = reply.choices[0].message.tool_calls ?? [];
    if (calls.length === 0) return reply.choices[0].message.content;
    const reads = calls.filter((c) => READING.has(c.function.name));
    const writes = calls.filter((c) => !READING.has(c.function.name));
    await Promise.all(reads.map(async (c) => {
      const result = await ctx.runTool(c.function.name, JSON.parse(c.function.arguments));
      messages.push({ role: "tool", tool_call_id: c.id, content: result });
    }));
    for (const c of writes) {
      const result = await ctx.runTool(c.function.name, JSON.parse(c.function.arguments));
      messages.push({ role: "tool", tool_call_id: c.id, content: result });
    }
  }
}
"#,
    ),
    (
        "main.ts",
        r#"
import { Agent } from "./agent";
import { buildTools, runTool } from "./tools";

const agent = new Agent({ buildTools, runTool });
export const chat = (messages: any[]) => agent.run(messages);
"#,
    ),
    (
        "tools.ts",
        r#"
export type Tool = { type: "function"; function: { name: string; description: string; parameters: any } };

export function buildTools(): Tool[] {
  return [
    { type: "function", function: { name: "find_ship", description: "f", parameters: { type: "object", properties: { HARBOUR: { type: "string" } }, required: ["HARBOUR"] } } },
    { type: "function", function: { name: "book_berth", description: "b", parameters: { type: "object", properties: { shipId: { type: "string" }, nights: { type: "number" } }, required: ["shipId", "nights"] } } },
  ];
}

export async function runTool(name: string, args: Record<string, any>): Promise<string> {
  switch (name) {
    case "find_ship": return JSON.stringify(await find(args.harbour.trim()));
    case "book_berth": return JSON.stringify(await book(args.shipId.trim(), args.nights));
    default: return JSON.stringify({ error: "unknown tool" });
  }
}
"#,
    ),
];

const HELD_BY_PARAMETER_TS: App = &[
    (
        "agent.ts",
        r#"
import OpenAI from "openai";
import { loop } from "./loop";
export class Agent {
  private client = new OpenAI();
  constructor(private readonly buildTools: () => any[], private readonly runTool: (name: string, args: any) => Promise<string>) {}
  async run(messages: any[]) {
    return loop({ client: this.client, buildTools: this.buildTools, runTool: this.runTool }, messages);
  }
}
"#,
    ),
    (
        "main.ts",
        r#"
import { Agent } from "./agent";
import { buildTools, runTool } from "./tools";

const agent = new Agent(() => buildTools(), (name, args) => runTool(name, args));
export const chat = (messages: any[]) => agent.run(messages);
"#,
    ),
];

const ASKED_TS: App = &[
    (
        "agent.ts",
        r#"
import Anthropic from "@anthropic-ai/sdk";
import { TOOLS, type AgentTool } from "./tools";

const byName = new Map<string, AgentTool>(TOOLS.map((t) => [t.spec.name, t]));

export async function* turn(messages: any[], approve: (name: string, input: unknown) => Promise<boolean>) {
  const reply = await new Anthropic().messages.create({ model: "m", max_tokens: 1000, messages, tools: TOOLS.map((t) => t.spec) });
  for (const block of reply.content) {
    if (block.type !== "tool_use") continue;
    yield { type: "tool_start", name: block.name, input: block.input };
    const tool = byName.get(block.name);
    if (!tool) { messages.push({ role: "user", content: "unknown tool" }); continue; }
    if (tool.risky && !(await approve(block.name, block.input))) {
      yield { type: "tool_denied", name: block.name };
      continue;
    }
    const result = await tool.run(block.input);
    yield { type: "tool_end", name: block.name, result };
    messages.push({ role: "user", content: [{ type: "tool_result", tool_use_id: block.id, content: result }] });
  }
}
"#,
    ),
    (
        "tools.ts",
        r#"
export interface AgentTool { spec: { name: string; description: string; input_schema: any }; risky?: boolean; run: (input: any) => Promise<string> }

const findShip: AgentTool = {
  spec: { name: "find_ship", description: "f", input_schema: { type: "object", properties: { HARBOUR: { type: "string" } }, required: ["HARBOUR"] } },
  run: async (input) => find(input.harbour.trim()),
};
const bookBerth: AgentTool = {
  spec: { name: "book_berth", description: "b", input_schema: { type: "object", properties: { shipId: { type: "string" }, nights: { type: "number" } }, required: ["shipId", "nights"] } },
  risky: true,
  run: async ({ shipId, nights }) => book(shipId.trim(), nights),
};
export const TOOLS: AgentTool[] = [findShip, bookBerth];
"#,
    ),
];

const ASKED_PY: App = &[
    (
        "agent.py",
        r#"
import anthropic

from .tools import TOOLS

BY_NAME = {tool.spec["name"]: tool for tool in TOOLS}


async def turn(messages, approve):
    reply = await anthropic.AsyncAnthropic().messages.create(model="m", max_tokens=1000, messages=messages, tools=[tool.spec for tool in TOOLS])
    for block in reply.content:
        if block.type != "tool_use":
            continue
        yield {"type": "tool_start", "name": block.name, "input": block.input}
        tool = BY_NAME.get(block.name)
        if tool is None:
            messages.append({"role": "user", "content": "unknown tool"})
            continue
        if tool.risky and not await approve(block.name, block.input):
            yield {"type": "tool_denied", "name": block.name}
            continue
        result = await tool.run(block.input)
        messages.append({"role": "user", "content": [{"type": "tool_result", "tool_use_id": block.id, "content": result}]})
"#,
    ),
    (
        "tools.py",
        r#"
from dataclasses import dataclass
from typing import Any, Awaitable, Callable


@dataclass
class AgentTool:
    spec: dict
    run: Callable[[dict], Awaitable[Any]]
    risky: bool = False


async def find_ship(args):
    return await find(args["harbour"])


async def book_berth(args):
    return await book(args["ship_id"], args["nights"])


TOOLS = [
    AgentTool(spec={"name": "find_ship", "description": "f", "input_schema": {"type": "object", "properties": {"HARBOUR": {"type": "string"}}, "required": ["HARBOUR"]}}, run=find_ship),
    AgentTool(spec={"name": "book_berth", "description": "b", "input_schema": {"type": "object", "properties": {"ship_id": {"type": "string"}, "nights": {"type": "integer"}}, "required": ["ship_id", "nights"]}}, run=book_berth, risky=True),
]
"#,
    ),
];

/// Each app with a change after which the code no longer shows what reaches the tool.
const APPS: [(App, &[(&str, &str)]); 7] = [
    (
        REGISTRY_PY,
        &[(
            "spec.handler(ctx, arguments)",
            "spec.handler(ctx, reshaped(ctx, arguments))",
        )],
    ),
    (
        OWN_CALL_PY,
        &[(
            "run_tool(call.tool, call.params)",
            "run_tool(call.tool, reshaped(call.params))",
        )],
    ),
    (
        OWN_CALL_TS,
        &[(
            "runTool(call.tool, call.params)",
            "runTool(call.tool, reshaped(call.params))",
        )],
    ),
    // Another function is held as well, and nobody sees which.
    (
        HELD_PY,
        &[(
            "Agent(build_tools, run_tool)",
            "Agent(build_tools, chosen(run_tool))",
        )],
    ),
    (
        HELD_TS,
        &[(
            "new Agent({ buildTools, runTool })",
            "new Agent({ buildTools, runTool: chosen(runTool) })",
        )],
    ),
    // The person who is asked may give other arguments back.
    (
        ASKED_TS,
        &[
            (
                "if (tool.risky && !(await approve(block.name, block.input))) {",
                "const input = await approve(block.name, block.input);\n    if (!input) {",
            ),
            ("tool.run(block.input)", "tool.run(input)"),
        ],
    ),
    (
        ASKED_PY,
        &[
            (
                "if tool.risky and not await approve(block.name, block.input):",
                "answer = await approve(block.name, block.input)\n        if not answer:",
            ),
            ("tool.run(block.input)", "tool.run(answer)"),
        ],
    ),
];

#[test]
fn a_turn_in_a_form_of_the_apps_own_is_read_to_the_end() {
    for (app, _) in APPS {
        assert_eq!(counted(app, &[RIGHT]), (0, 0, 2), "{}", app[0].1);
        assert_eq!(counted(app, &[FAULT]), (1, 0, 1), "{}", app[0].1);
    }
}

#[test]
fn what_is_changed_or_chosen_out_of_sight_is_never_a_fault() {
    for (app, change) in APPS {
        for harbour in [RIGHT, FAULT] {
            let changes: Vec<_> = change.iter().copied().chain([harbour]).collect();
            let (certain, open, agree) = counted(app, &changes);
            assert_eq!((certain, open), (0, 2), "{agree} {}", app[0].1);
        }
    }
}

/// The class keeps the functions as parameters that are fields, with arrow functions around them.
#[test]
fn a_parameter_of_a_constructor_may_be_a_field() {
    let mut files = HELD_BY_PARAMETER_TS.to_vec();
    let others = HELD_TS
        .iter()
        .filter(|(path, _)| matches!(*path, "loop.ts" | "tools.ts"));
    files.extend(others);
    let files: App = files.leak();
    assert_eq!(counted(files, &[RIGHT]), (0, 0, 2));
    assert_eq!(counted(files, &[FAULT]), (1, 0, 1));
    // It is no field without the word before it.
    let plain = ("private readonly runTool", "runTool");
    let (certain, open, _) = counted(files, &[FAULT, plain]);
    assert_eq!((certain, open), (0, 2));
}

/// The turn only tells that a tool is wanted, and whoever listens runs it.
const TOLD: App = &[
    (
        "agent.ts",
        r#"
import Anthropic from "@anthropic-ai/sdk";
const tools = [
  { name: "find_ship", description: "f", input_schema: { type: "object", properties: { HARBOUR: { type: "string" } }, required: ["HARBOUR"] } },
];
export async function* turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", messages, tools });
  for (const block of reply.content) {
    if (block.type === "text") yield { type: "said", text: block.text };
    if (block.type === "tool_use") yield { type: "wanted", tool: block.name, params: block.input };
  }
}
"#,
    ),
    (
        "client.ts",
        r#"
import { turn } from "./agent";
export async function show(messages) {
  for await (const event of turn(messages)) {
    if (event.tool === "find_ship") await find(event.params.harbour.trim());
  }
}
"#,
    ),
];

#[test]
fn whoever_listens_to_a_turn_runs_the_tool() {
    assert_eq!(counted(TOLD, &[RIGHT]), (0, 0, 1));
    assert_eq!(counted(TOLD, &[FAULT]), (1, 0, 0));
    let unclear = ("event.params.harbour", "reshaped(event).harbour");
    assert_eq!(counted(TOLD, &[FAULT, unclear]).0, 0);
    // The one who listens is not here.
    let gone = ("event.tool === \"find_ship\"", "event.done");
    let (certain, open, _) = counted(TOLD, &[FAULT, gone]);
    assert_eq!((certain, open), (0, 1));
}

/// The same two keys in a file that no such call gets to are something else.
#[test]
fn a_command_with_the_same_keys_is_no_tool_call() {
    let command = (
        "jobs/nightly.ts",
        "export function nightly(job) {\n  if (job.tool === \"find_ship\") sweep(job.params.quay.trim());\n}\n",
    );
    let mut files = TOLD.to_vec();
    files.push(command);
    assert_eq!(counted(files.leak(), &[RIGHT]), (0, 0, 1));
}
