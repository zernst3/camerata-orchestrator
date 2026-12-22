//! Tools in Python, each case with a twin that yields nothing.

use super::*;

#[test]
fn three_tools_passed_to_an_openai_call_are_three_entries_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()
TOOLS = [
    {"type": "function", "function": {"name": "search_orders", "parameters": {}}},
    {"type": "function", "function": {"name": "refund_order", "parameters": {}}},
    {"type": "function", "function": {"name": "run_shell", "parameters": {}}},
]

def answer(question):
    return client.chat.completions.create(model="acme-chat-4", messages=[], tools=TOOLS)
"#,
    );
    complete_tools(&site, &["refund_order", "run_shell", "search_orders"]);
    let shell = tool(&site, "run_shell");
    assert_eq!(shell.defined_at.line, 7);
    assert_eq!(kind(shell), Some(ToolKind::Function));
}

#[test]
fn twin_a_call_with_no_tools_has_none_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()
TOOLS = [{"type": "function", "function": {"name": "search_orders"}}]

def answer(question):
    return client.chat.completions.create(model="acme-chat-4", messages=[])
"#,
    );
    no_tools(&site);
}

#[test]
fn a_tool_list_built_at_runtime_says_so_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

def answer(question, registry):
    tools = registry.tools_for(question)
    return client.chat.completions.create(model="acme-chat-4", messages=[], tools=tools)
"#,
    );
    tools_not_determined(&site, "tools set at runtime, not enumerated");
}

#[test]
fn a_tool_list_appended_to_says_so_py() {
    let site = one(
        "app/agent.py",
        r#"import anthropic

client = anthropic.Anthropic()

def answer(extra):
    tools = [{"name": "lookup", "input_schema": {}}]
    tools.append(extra)
    return client.messages.create(model="acme-opus-1", max_tokens=10, messages=[], tools=tools)
"#,
    );
    tools_not_determined(&site, "tools set at runtime, not enumerated");
}

#[test]
fn twin_a_literal_list_added_to_a_literal_list_is_complete_py() {
    let site = one(
        "app/agent.py",
        r#"import anthropic

client = anthropic.Anthropic()
BASE = [{"name": "lookup", "input_schema": {}}]
MORE = BASE + [{"name": "cancel", "input_schema": {}}]

def answer():
    return client.messages.create(model="acme-opus-1", max_tokens=10, messages=[], tools=MORE)
"#,
    );
    complete_tools(&site, &["cancel", "lookup"]);
}

// ── LangChain decorators, lists and agents ──────────────────────────────────────────────────────

#[test]
fn langchain_tool_decorators_bound_to_a_model_py() {
    let site = one(
        "app/chain.py",
        r#"from langchain_openai import ChatOpenAI
from langchain_core.tools import tool

@tool
def search_docs(query: str) -> str:
    """Search the docs."""
    return ""

@tool("run_shell")
def shell(command: str) -> str:
    """Run a command."""
    return ""

model = ChatOpenAI(model="acme-mini-1").bind_tools([search_docs, shell])
"#,
    );
    complete_tools(&site, &["run_shell", "search_docs"]);
    assert_eq!(tool(&site, "run_shell").defined_at.line, 10);
}

#[test]
fn twin_decorated_tools_never_bound_are_not_the_calls_py() {
    let site = one(
        "app/chain.py",
        r#"from langchain_openai import ChatOpenAI
from langchain_core.tools import tool

@tool
def search_docs(query: str) -> str:
    """Search the docs."""
    return ""

model = ChatOpenAI(model="acme-mini-1")
reply = model.invoke("hi")
"#,
    );
    no_tools(&site);
}

#[test]
fn a_langgraph_agent_gets_its_tools_py() {
    let site = one(
        "app/agent.py",
        r#"from langchain_anthropic import ChatAnthropic
from langgraph.prebuilt import create_react_agent

def lookup(order_id: str) -> str:
    return ""

def cancel(order_id: str) -> str:
    return ""

llm = ChatAnthropic(model="acme-opus-1")
agent = create_react_agent(llm, [lookup, cancel])
"#,
    );
    complete_tools(&site, &["cancel", "lookup"]);
}

#[test]
fn a_tool_imported_from_another_module_is_not_determined_py() {
    let site = one(
        "app/agent.py",
        r#"from langchain_anthropic import ChatAnthropic
from app.tools import lookup

llm = ChatAnthropic(model="acme-opus-1").bind_tools([lookup])
"#,
    );
    tools_not_determined(&site, "app.tools");
}

// ── Gemini ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn gemini_function_declarations_in_a_config_py() {
    let site = one(
        "app/gemini.py",
        r#"from google import genai
from google.genai import types

client = genai.Client()
lookup = types.FunctionDeclaration(name="lookup_order", description="find an order")

def answer():
    return client.models.generate_content(
        model="acme-pro-1",
        contents="hi",
        config=types.GenerateContentConfig(
            tools=[types.Tool(function_declarations=[lookup]), types.Tool(google_search=types.GoogleSearch())]
        ),
    )
"#,
    );
    complete_tools(&site, &["google_search", "lookup_order"]);
    assert_eq!(
        kind(tool(&site, "google_search")),
        Some(ToolKind::ProviderTool)
    );
}

#[test]
fn twin_gemini_call_with_a_config_and_no_tools_py() {
    let site = one(
        "app/gemini.py",
        r#"from google import genai
from google.genai import types

client = genai.Client()

def answer():
    return client.models.generate_content(
        model="acme-pro-1",
        contents="hi",
        config=types.GenerateContentConfig(temperature=0),
    )
"#,
    );
    no_tools(&site);
}

#[test]
fn an_embedding_call_has_no_tools_py() {
    let site = one(
        "app/embed.py",
        r#"from openai import OpenAI

client = OpenAI()
vec = client.embeddings.create(model="acme-embed-3", input="hi")
"#,
    );
    no_tools(&site);
}

// ── A list used anywhere but a tool slot (#460 review, round 1, must-fix 3) ────────────────────

#[test]
fn a_list_passed_to_another_function_before_the_call_is_set_at_runtime_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

def answer(messages):
    tools = [{"type": "function", "function": {"name": "search_orders"}}]
    register_default_tools(tools)
    return client.chat.completions.create(model="acme-chat-4", messages=messages, tools=tools)
"#,
    );
    tools_not_determined(&site, TOOLS_SET_AT_RUNTIME);
}

#[test]
fn an_alias_grown_with_append_is_set_at_runtime_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

def answer(messages, extra):
    tools = [{"type": "function", "function": {"name": "search_orders"}}]
    more = tools
    more.append(extra)
    return client.chat.completions.create(model="acme-chat-4", messages=messages, tools=tools)
"#,
    );
    tools_not_determined(&site, TOOLS_SET_AT_RUNTIME);
}

#[test]
fn a_list_kept_on_an_object_is_set_at_runtime_py() {
    let site = one(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

class Agent:
    def answer(self, messages):
        tools = [{"type": "function", "function": {"name": "search_orders"}}]
        self.tools = tools
        self.prepare()
        return client.chat.completions.create(model="acme-chat-4", messages=messages, tools=tools)
"#,
    );
    tools_not_determined(&site, TOOLS_SET_AT_RUNTIME);
}

#[test]
fn a_module_list_another_file_imports_is_set_at_runtime_py() {
    let inv = inventory(&[
        (
            "app/agent.py",
            r#"from openai import OpenAI

client = OpenAI()
TOOLS = [{"type": "function", "function": {"name": "search_orders"}}]

def answer(messages):
    return client.chat.completions.create(model="acme-chat-4", messages=messages, tools=TOOLS)
"#,
        ),
        (
            "app/plugins.py",
            "from app.agent import TOOLS\n\nTOOLS.append({\"type\": \"function\", \"function\": {\"name\": \"run_shell\"}})\n",
        ),
    ]);
    let site = &inv.map.call_sites()[0];
    tools_not_determined(site, TOOLS_SET_AT_RUNTIME);
    tools_not_determined(site, "app/plugins.py");
}

#[test]
fn twin_one_list_passed_to_two_model_calls_and_nothing_else_stays_complete_py() {
    let inv = inventory(&[(
        "app/agent.py",
        r#"from openai import OpenAI

client = OpenAI()

def answer(messages):
    tools = [{"type": "function", "function": {"name": "search_orders"}}]
    first = client.chat.completions.create(model="acme-chat-4", messages=messages, tools=tools)
    return client.chat.completions.create(model="acme-chat-4", messages=messages, tools=tools)
"#,
    )]);
    let sites = inv.map.call_sites();
    assert_eq!(sites.len(), 2);
    for site in sites {
        complete_tools(site, &["search_orders"]);
    }
}

/// The same shape in Python, with `*`.
#[test]
fn a_list_put_together_from_too_many_values_is_not_enumerated_py() {
    let mut source = String::from(
        "from openai import OpenAI\n\nclient = OpenAI()\n\ndef answer():\n    t0 = [{\"type\": \"function\", \"function\": {\"name\": \"search_orders\"}}]\n",
    );
    for i in 1..8 {
        let spread = vec![format!("*t{}", i - 1); 10].join(", ");
        source.push_str(&format!("    t{i} = [{spread}]\n"));
    }
    source.push_str(
        "    return client.chat.completions.create(model=\"acme-chat-4\", messages=[], tools=t7)\n",
    );
    tools_not_determined(
        &one("app/agent.py", &source),
        "more values than this extractor follows",
    );
}
