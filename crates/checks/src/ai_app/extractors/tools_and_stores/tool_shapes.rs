//! Where tools are given to a model, by call shape (#460).
//!
//! - **On the call itself**: the option or keyword that holds the tool list ([`TOOL_KEYS`]), or
//!   the same under a Gemini `config` ([`CONFIG_KEYS`]). The keys are the request fields of the
//!   SDKs the call-site table (#458) reads: `tools` (OpenAI, Anthropic, Mistral, Google, the
//!   Vercel AI SDK), OpenAI's older `functions`, and Anthropic's `mcp_servers`.
//! - **On a model object a call site makes** (a LangChain chat model, a Gemini
//!   `GenerativeModel`, a LlamaIndex LLM): a method that binds tools to it ([`BINDERS`]), or an
//!   agent factory it is passed to with a tool list ([`AGENT_FACTORIES`]). A method in
//!   [`NEUTRAL_METHODS`] or a call in [`NEUTRAL_SINKS`] uses the object without giving it tools.
//!   Any other use (returned, exported, passed to another function, a method not listed) means
//!   tools may be bound out of sight, so the list is not determined.
//!
//! Each name follows the library's public reference as of 2026-12-11 (LangChain's
//! `BaseChatModel.bind_tools` and agent constructors, LangGraph's `create_react_agent`,
//! LlamaIndex's `FunctionAgent` and `predict_and_call`, CrewAI's `Agent`, the Gemini SDKs'
//! `GenerativeModel` and `generate_content`).

/// Request keys that hold a tool list, and whether each holds MCP servers.
pub(super) const TOOL_KEYS: &[(&str, ListKind)] = &[
    ("tools", ListKind::Tools),
    ("functions", ListKind::Tools),
    ("mcp_servers", ListKind::McpServers),
    ("mcpServers", ListKind::McpServers),
];

/// Request keys whose value is a config object holding [`TOOL_KEYS`] (Gemini's `config`).
pub(super) const CONFIG_KEYS: &[&str] = &["config", "generation_config", "generationConfig"];

/// What a tool list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListKind {
    Tools,
    McpServers,
}

/// A call that gives tools to a model object passed to it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Factory {
    /// The callee's last name segment.
    pub name: &'static str,
    /// Where the model object goes: a positional index and keyword (Python) or option keys
    /// (JavaScript, in an options object argument).
    pub model_position: Option<usize>,
    pub model_keys: &'static [&'static str],
    pub tools_position: Option<usize>,
    pub tools_keys: &'static [&'static str],
}

const fn factory(
    name: &'static str,
    model_position: Option<usize>,
    model_keys: &'static [&'static str],
    tools_position: Option<usize>,
    tools_keys: &'static [&'static str],
) -> Factory {
    Factory {
        name,
        model_position,
        model_keys,
        tools_position,
        tools_keys,
    }
}

const MODEL: &[&str] = &["model", "llm"];
const TOOLS: &[&str] = &["tools"];

/// Agent factories, both languages. A JavaScript factory takes one options object.
pub(super) const AGENT_FACTORIES: &[Factory] = &[
    // LangGraph and LangChain (Python, positional or keyword).
    factory("create_react_agent", Some(0), MODEL, Some(1), TOOLS),
    factory("create_agent", Some(0), MODEL, Some(1), TOOLS),
    factory("create_tool_calling_agent", Some(0), MODEL, Some(1), TOOLS),
    factory("create_openai_tools_agent", Some(0), MODEL, Some(1), TOOLS),
    factory(
        "create_openai_functions_agent",
        Some(0),
        MODEL,
        Some(1),
        TOOLS,
    ),
    factory(
        "create_structured_chat_agent",
        Some(0),
        MODEL,
        Some(1),
        TOOLS,
    ),
    factory("create_json_chat_agent", Some(0), MODEL, Some(1), TOOLS),
    factory("create_xml_agent", Some(0), MODEL, Some(1), TOOLS),
    factory("initialize_agent", Some(1), MODEL, Some(0), TOOLS),
    // LlamaIndex and CrewAI (keyword only, or tools first).
    factory("FunctionAgent", None, MODEL, None, TOOLS),
    factory("ReActAgent", None, MODEL, None, TOOLS),
    factory("CodeActAgent", None, MODEL, None, TOOLS),
    factory("from_tools", None, MODEL, Some(0), TOOLS),
    factory("Agent", None, MODEL, None, TOOLS),
    // LangGraph and LangChain (JavaScript, one options object).
    factory("createReactAgent", None, MODEL, None, TOOLS),
    factory("createAgent", None, MODEL, None, TOOLS),
    factory("createToolCallingAgent", None, MODEL, None, TOOLS),
    factory("createOpenAIToolsAgent", None, MODEL, None, TOOLS),
    factory("createOpenAIFunctionsAgent", None, MODEL, None, TOOLS),
    factory("createStructuredChatAgent", None, MODEL, None, TOOLS),
    factory("createXmlAgent", None, MODEL, None, TOOLS),
    factory(
        "initializeAgentExecutorWithOptions",
        Some(1),
        MODEL,
        Some(0),
        TOOLS,
    ),
];

/// Methods on a model object that give it tools: the tool list's position and keys.
pub(super) const BINDERS: &[(&str, Option<usize>, &[&str])] = &[
    ("bind_tools", Some(0), TOOLS),
    ("bindTools", Some(0), TOOLS),
    ("bind", None, &["tools", "functions"]),
    // LlamaIndex LLMs.
    ("predict_and_call", Some(0), TOOLS),
    ("apredict_and_call", Some(0), TOOLS),
    ("chat_with_tools", Some(0), TOOLS),
    ("achat_with_tools", Some(0), TOOLS),
    ("stream_chat_with_tools", Some(0), TOOLS),
    // Gemini model objects take tools per request too.
    ("generate_content", None, TOOLS),
    ("generate_content_async", None, TOOLS),
    ("start_chat", None, TOOLS),
    ("generateContent", None, TOOLS),
    ("generateContentStream", None, TOOLS),
    ("startChat", None, TOOLS),
];

/// Methods on a model object that run it or wrap it without giving it tools.
pub(super) const NEUTRAL_METHODS: &[&str] = &[
    "invoke",
    "ainvoke",
    "stream",
    "astream",
    "batch",
    "abatch",
    "astream_events",
    "astream_log",
    "streamEvents",
    "with_structured_output",
    "withStructuredOutput",
    "with_config",
    "withConfig",
    "with_retry",
    "withRetry",
    "with_fallbacks",
    "withFallbacks",
    "get_num_tokens",
    "getNumTokens",
    "predict",
    "apredict",
    "predict_messages",
    "generate",
    "agenerate",
    "call",
    "pipe",
    "complete",
    "acomplete",
    "chat",
    "achat",
    "stream_complete",
    "stream_chat",
    "count_tokens",
    "countTokens",
    "embedContent",
    "embed_content",
];

/// Calls that take a model object to compose it, never to give it tools.
pub(super) const NEUTRAL_SINKS: &[&str] = &[
    "pipe",
    "from",
    "RunnableSequence",
    "LLMChain",
    "ConversationChain",
    "from_chain_type",
    "from_llm",
    "create_stuff_documents_chain",
    "create_history_aware_retriever",
    "load_qa_chain",
    "createStuffDocumentsChain",
    "createHistoryAwareRetriever",
    "loadQAStuffChain",
];

/// Keys of a Gemini tool object that name a tool the provider runs.
pub(super) const GEMINI_PROVIDER_TOOLS: &[&str] = &[
    "googleSearch",
    "google_search",
    "googleSearchRetrieval",
    "google_search_retrieval",
    "codeExecution",
    "code_execution",
    "urlContext",
    "url_context",
    "googleMaps",
    "google_maps",
    "fileSearch",
    "file_search",
    "computerUse",
    "computer_use",
];

/// Keys of a Gemini tool object that hold function declarations.
pub(super) const FUNCTION_DECLARATIONS: &[&str] =
    &["functionDeclarations", "function_declarations"];
