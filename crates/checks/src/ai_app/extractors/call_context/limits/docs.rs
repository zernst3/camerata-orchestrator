//! What each library documents about the three limits: where the code sets them, and what holds
//! when it does not. The one reviewed table of the limits extractor (#382).
//!
//! Every default here was read on the publisher's own page on [`READ_ON`]; [`SOURCES`] names the
//! page of each. A library whose page was not read says so ([`Unset::NotRead`]): its calls are
//! then not determined, never a finding. Never fill a default in from memory.
//!
//! A documented default that ends the wait is a limit, however long it is (ten minutes for the
//! OpenAI and Anthropic SDKs). Whether it is a good one is not this table's question.

use crate::ai_app::inventory::Operation;
use crate::model_calls::table::SdkLang;

/// The date the pages of [`SOURCES`] were opened.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const READ_ON: &str = "2026-12-22";

/// Where the code sets a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The request: the first options object of the call, or a Python keyword.
    Request(&'static [&'static str]),
    /// The second argument of a JavaScript call: its request options.
    SecondArgument(&'static [&'static str]),
}

/// What holds when the code sets nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unset {
    /// This kind of call has no such limit.
    NotNeeded,
    /// Documented: no limit until the code sets one.
    NoLimit,
    /// Documented: this limit.
    Library(&'static str),
    /// Documented, and it depends on something the code at the call does not show.
    Depends(&'static str),
    /// The page was not read.
    NotRead,
}

/// One limit of one kind of call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limit {
    pub(crate) places: &'static [Place],
    /// Where the library's client takes it, inside the client's options.
    pub(crate) on_client: &'static [&'static [&'static str]],
    pub(crate) unset: Unset,
}

const fn limit(places: &'static [Place], unset: Unset) -> Limit {
    Limit {
        places,
        on_client: &[],
        unset,
    }
}

const NOT_NEEDED: Limit = limit(&[], Unset::NotNeeded);

/// The limits of one kind of call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Docs {
    pub(crate) output: Limit,
    pub(crate) time: Limit,
    pub(crate) steps: Limit,
    /// Options that hold an abort signal, which may be a timer's.
    pub(crate) signals: &'static [Place],
    /// The keys of a time limit written as an object (`timeout: { totalMs: 9000 }`).
    pub(crate) time_keys: &'static [&'static str],
    /// The library reads a time limit of zero as none.
    pub(crate) zero_is_none: bool,
}

const DOCS: Docs = Docs {
    output: NOT_NEEDED,
    time: limit(&[], Unset::NotRead),
    steps: NOT_NEEDED,
    signals: &[],
    time_keys: &[],
    zero_is_none: false,
};

/// The libraries the table knows, one per language and package family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Family {
    OpenAi,
    Anthropic,
    Google,
    Mistral,
    AiSdk,
    LangChainOpenAi,
    LangChainAnthropic,
    LangChainGoogle,
    LangChainMistral,
    /// LangChain's `init_chat_model`, whose provider is a setting.
    LangChainAny,
    LlamaOpenAi,
    LlamaAnthropic,
    LlamaMistral,
    /// A library whose page was not read for its limits.
    NotRead,
}

impl Family {
    /// The calls are methods of a client the code makes.
    pub(crate) fn has_client(self) -> bool {
        matches!(
            self,
            Family::OpenAi | Family::Anthropic | Family::Google | Family::Mistral
        )
    }

    /// The entry on the map is the object that holds the model, which the code calls later.
    pub(crate) fn is_model_object(self) -> bool {
        matches!(
            self,
            Family::LangChainOpenAi
                | Family::LangChainAnthropic
                | Family::LangChainGoogle
                | Family::LangChainMistral
                | Family::LangChainAny
                | Family::LlamaOpenAi
                | Family::LlamaAnthropic
                | Family::LlamaMistral
        )
    }
}

/// The family of a library as the map names it. A call whose client is made elsewhere can name
/// several (`a or b`): they must agree.
pub(crate) fn family(lang: SdkLang, library: &str) -> Family {
    let mut families = library.split(" or ").map(|one| family_of(lang, one));
    let first = families.next().unwrap_or(Family::NotRead);
    if families.all(|f| f == first) {
        first
    } else {
        Family::NotRead
    }
}

fn family_of(lang: SdkLang, library: &str) -> Family {
    match (lang, library) {
        (SdkLang::Ecma, "openai" | "@openai/openai") | (SdkLang::Python, "openai") => {
            Family::OpenAi
        }
        (SdkLang::Ecma, module) if module.starts_with("@anthropic-ai/") => Family::Anthropic,
        (SdkLang::Python, "anthropic") => Family::Anthropic,
        (SdkLang::Ecma, "@google/genai") | (SdkLang::Python, "google.genai") => Family::Google,
        (SdkLang::Ecma, "@mistralai/mistralai") | (SdkLang::Python, "mistralai") => Family::Mistral,
        (SdkLang::Ecma, "ai" | "@ai-sdk/rsc") => Family::AiSdk,
        (SdkLang::Ecma, "@langchain/openai") | (SdkLang::Python, "langchain_openai") => {
            Family::LangChainOpenAi
        }
        (SdkLang::Ecma, "@langchain/anthropic") | (SdkLang::Python, "langchain_anthropic") => {
            Family::LangChainAnthropic
        }
        (SdkLang::Ecma, "@langchain/google-genai")
        | (SdkLang::Python, "langchain_google_genai") => Family::LangChainGoogle,
        (SdkLang::Ecma, "@langchain/mistralai") | (SdkLang::Python, "langchain_mistralai") => {
            Family::LangChainMistral
        }
        (SdkLang::Python, "langchain.chat_models") => Family::LangChainAny,
        (SdkLang::Python, "llama_index.llms.openai") => Family::LlamaOpenAi,
        (SdkLang::Python, "llama_index.llms.anthropic") => Family::LlamaAnthropic,
        (SdkLang::Python, "llama_index.llms.mistralai") => Family::LlamaMistral,
        _ => Family::NotRead,
    }
}

/// One call, as the table reads it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Call<'c> {
    pub(crate) lang: SdkLang,
    pub(crate) family: Family,
    /// The method path as the code writes it (`openai.chat.completions.create`).
    pub(crate) callee: &'c str,
    pub(crate) operation: Option<Operation>,
    pub(crate) provider: Option<&'c str>,
}

const FILLED_IN: &str = "the library fills in a limit of its own when the code sets none, and it \
                         depends on the model";
const REQUIRED: &str = "the provider refuses a request that sets none, and the code at the call \
                        does not show one";
const PROVIDER_DECIDES: &str = "what holds when the code sets none depends on the provider, which \
                                the code at the call does not show";
/// The JavaScript runtime's own request function.
pub(crate) const RUNTIME_DECIDES: &str =
    "the code sets none, and whether the place it runs in ends a long request by itself is not \
     shown in the code";
const CHAT_MESSAGES: &str = "each message of the chat can set its own, and those calls are not \
                             followed";
const PLAIN_CALLS: &str = "calls that wait have no limit and streams read with async have one, \
                           and the file does not show that every use is a call that waits";

const NODE_TEN: Limit = Limit {
    places: &[Place::SecondArgument(&["timeout"])],
    on_client: &[&["timeout"]],
    unset: Unset::Library("10 minutes"),
};
const PYTHON_TEN: Limit = Limit {
    places: &[Place::Request(&["timeout"])],
    on_client: &[&["timeout"]],
    unset: Unset::Library("10 minutes"),
};
const CHAT_KEYS: &[Place] = &[
    Place::Request(&["max_completion_tokens"]),
    Place::Request(&["max_tokens"]),
];

/// What the library documents for `call`. A call whose kind the map does not know has open
/// output and step limits, and its library's time limit.
pub(crate) fn docs_for(call: Call<'_>) -> Docs {
    let mut docs = known_kind(call);
    match call.operation {
        Some(Operation::Generation | Operation::AgentRun) => {}
        Some(_) => {
            docs.output = NOT_NEEDED;
            docs.steps = NOT_NEEDED;
        }
        None => {
            docs.output.unset = Unset::NotRead;
            docs.steps = limit(&[], Unset::NotRead);
        }
    }
    docs
}

fn known_kind(call: Call<'_>) -> Docs {
    let python = call.lang == SdkLang::Python;
    let named = |part: &str| call.callee.contains(part);
    match call.family {
        Family::OpenAi => {
            let output = if named("responses.") {
                limit(&[Place::Request(&["max_output_tokens"])], Unset::NoLimit)
            } else if named("chat.completions.") {
                limit(CHAT_KEYS, Unset::NoLimit)
            } else {
                // The older completions endpoint: its default was not read.
                limit(&[Place::Request(&["max_tokens"])], Unset::NotRead)
            };
            Docs {
                output,
                time: if python { PYTHON_TEN } else { NODE_TEN },
                steps: if named("runTools") {
                    limit(
                        &[Place::SecondArgument(&["maxChatCompletions"])],
                        Unset::Library("10 requests"),
                    )
                } else {
                    NOT_NEEDED
                },
                ..DOCS
            }
        }
        Family::Anthropic => Docs {
            output: limit(
                &[
                    Place::Request(&["max_tokens"]),
                    Place::Request(&["max_tokens_to_sample"]),
                ],
                Unset::Depends(REQUIRED),
            ),
            time: if python { PYTHON_TEN } else { NODE_TEN },
            steps: if named("toolRunner") || named("tool_runner") {
                limit(&[Place::Request(&["max_iterations"])], Unset::NoLimit)
            } else {
                NOT_NEEDED
            },
            ..DOCS
        },
        Family::Google => google(python, named("chats."), named("interactions.")),
        Family::Mistral => Docs {
            output: if python {
                limit(&[Place::Request(&["max_tokens"])], Unset::NoLimit)
            } else {
                limit(&[Place::Request(&["maxTokens"])], Unset::NoLimit)
            },
            time: if python {
                Limit {
                    places: &[Place::Request(&["timeout_ms"])],
                    on_client: &[&["timeout_ms"]],
                    unset: Unset::Library("5 minutes"),
                }
            } else {
                Limit {
                    places: &[Place::SecondArgument(&["timeoutMs"])],
                    on_client: &[&["timeoutMs"]],
                    unset: Unset::Library("5 minutes"),
                }
            },
            ..DOCS
        },
        Family::AiSdk => Docs {
            output: limit(
                &[
                    Place::Request(&["maxOutputTokens"]),
                    // The name before version 5.
                    Place::Request(&["maxTokens"]),
                ],
                match call.provider {
                    Some("openai" | "google" | "mistral") => Unset::NoLimit,
                    Some("anthropic") => Unset::Depends(FILLED_IN),
                    _ => Unset::Depends(PROVIDER_DECIDES),
                },
            ),
            time: limit(
                &[Place::Request(&["timeout"])],
                Unset::Depends(RUNTIME_DECIDES),
            ),
            steps: limit(
                &[
                    Place::Request(&["stopWhen"]),
                    // The name before version 5.
                    Place::Request(&["maxSteps"]),
                ],
                Unset::Library("1 step"),
            ),
            signals: &[Place::Request(&["abortSignal"])],
            time_keys: &["totalMs", "stepMs", "firstChunkMs", "chunkMs"],
            ..DOCS
        },
        Family::LangChainOpenAi if python => Docs {
            output: limit(
                &[
                    Place::Request(&["max_tokens"]),
                    Place::Request(&["max_completion_tokens"]),
                ],
                Unset::NoLimit,
            ),
            time: limit(
                &[
                    Place::Request(&["timeout"]),
                    Place::Request(&["request_timeout"]),
                ],
                Unset::Depends(PLAIN_CALLS),
            ),
            ..DOCS
        },
        Family::LangChainOpenAi => Docs {
            output: limit(
                &[
                    Place::Request(&["maxTokens"]),
                    Place::Request(&["maxCompletionTokens"]),
                ],
                Unset::NoLimit,
            ),
            time: limit(
                &[
                    Place::Request(&["timeout"]),
                    Place::Request(&["configuration", "timeout"]),
                ],
                // Embeddings are another class, whose page was not read.
                if named("Embeddings") {
                    Unset::NotRead
                } else {
                    Unset::Library("10 minutes")
                },
            ),
            ..DOCS
        },
        Family::LangChainAnthropic if python => Docs {
            output: limit(
                &[
                    Place::Request(&["max_tokens"]),
                    Place::Request(&["max_tokens_to_sample"]),
                ],
                Unset::Depends(FILLED_IN),
            ),
            time: limit(
                &[
                    Place::Request(&["timeout"]),
                    Place::Request(&["default_request_timeout"]),
                ],
                Unset::Depends(PLAIN_CALLS),
            ),
            ..DOCS
        },
        Family::LangChainAnthropic => Docs {
            output: limit(&[Place::Request(&["maxTokens"])], Unset::Depends(FILLED_IN)),
            time: limit(
                &[Place::Request(&["clientOptions", "timeout"])],
                Unset::Library("10 minutes"),
            ),
            ..DOCS
        },
        Family::LangChainGoogle if python => Docs {
            output: limit(
                &[
                    Place::Request(&["max_output_tokens"]),
                    Place::Request(&["max_tokens"]),
                ],
                Unset::NoLimit,
            ),
            time: limit(
                &[
                    Place::Request(&["timeout"]),
                    Place::Request(&["request_timeout"]),
                ],
                Unset::NoLimit,
            ),
            ..DOCS
        },
        Family::LangChainGoogle => Docs {
            output: limit(&[Place::Request(&["maxOutputTokens"])], Unset::NoLimit),
            ..DOCS
        },
        Family::LangChainMistral if python => Docs {
            output: limit(&[Place::Request(&["max_tokens"])], Unset::NoLimit),
            time: limit(&[Place::Request(&["timeout"])], Unset::Library("2 minutes")),
            ..DOCS
        },
        Family::LangChainMistral => Docs {
            output: limit(&[Place::Request(&["maxTokens"])], Unset::NoLimit),
            ..DOCS
        },
        Family::LangChainAny => Docs {
            output: limit(
                &[Place::Request(&["max_tokens"])],
                match call.provider {
                    Some("openai" | "google" | "mistral") => Unset::NoLimit,
                    Some("anthropic") => Unset::Depends(FILLED_IN),
                    _ => Unset::Depends(PROVIDER_DECIDES),
                },
            ),
            time: limit(
                &[Place::Request(&["timeout"])],
                Unset::Depends(PROVIDER_DECIDES),
            ),
            ..DOCS
        },
        Family::LlamaOpenAi => Docs {
            output: limit(&[Place::Request(&["max_tokens"])], Unset::NoLimit),
            time: limit(&[Place::Request(&["timeout"])], Unset::Library("1 minute")),
            ..DOCS
        },
        Family::LlamaAnthropic => Docs {
            output: limit(
                &[Place::Request(&["max_tokens"])],
                Unset::Library("512 tokens"),
            ),
            time: limit(&[Place::Request(&["timeout"])], Unset::NoLimit),
            ..DOCS
        },
        Family::LlamaMistral => Docs {
            output: limit(
                &[Place::Request(&["max_tokens"])],
                Unset::Library("512 tokens"),
            ),
            time: limit(&[Place::Request(&["timeout"])], Unset::Library("2 minutes")),
            ..DOCS
        },
        Family::NotRead => Docs {
            output: limit(&[], Unset::NotRead),
            ..DOCS
        },
    }
}

/// The AI SDK's functions that take a model and send no request: they wrap it for a later call.
pub(crate) fn makes_no_request(function: &str) -> bool {
    matches!(
        function,
        "wrapLanguageModel" | "experimental_wrapLanguageModel" | "customProvider"
    )
}

/// The SDK methods that count what a request would send: the model writes no answer.
pub(crate) fn writes_no_answer(method: &str) -> bool {
    matches!(
        method,
        "countTokens" | "count_tokens" | "computeTokens" | "compute_tokens"
    )
}

/// Google's Gen AI SDK, whose limits sit inside `config`.
fn google(python: bool, chat: bool, interaction: bool) -> Docs {
    if interaction {
        return Docs {
            output: limit(&[], Unset::NotRead),
            ..DOCS
        };
    }
    let unset = if chat {
        Unset::Depends(CHAT_MESSAGES)
    } else {
        Unset::NoLimit
    };
    let (output, time): (&'static [Place], Limit) = if python {
        (
            &[Place::Request(&["config", "max_output_tokens"])],
            Limit {
                places: &[Place::Request(&["config", "http_options", "timeout"])],
                on_client: &[&["http_options", "timeout"]],
                unset,
            },
        )
    } else {
        (
            &[Place::Request(&["config", "maxOutputTokens"])],
            Limit {
                places: &[Place::Request(&["config", "httpOptions", "timeout"])],
                on_client: &[&["httpOptions", "timeout"]],
                unset,
            },
        )
    };
    Docs {
        output: limit(output, unset),
        time,
        signals: &[Place::Request(&["config", "abortSignal"])],
        zero_is_none: true,
        ..DOCS
    }
}

/// The time limit of a plain HTTP request with nothing set, by the HTTP library.
pub(crate) fn http_time(library: &str) -> Unset {
    match library {
        "requests" | "urllib" | "axios" | "got" => Unset::NoLimit,
        "httpx" => Unset::Library("5 seconds without an answer"),
        "aiohttp" => Unset::Library("5 minutes"),
        "ky" => Unset::Library("10 seconds"),
        // Both use the runtime's own request function.
        "fetch" | "ofetch" => Unset::Depends(RUNTIME_DECIDES),
        _ => Unset::NotRead,
    }
}

/// Every page the table and the readers rest on: what it settles, and its address. Opened on
/// [`READ_ON`].
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SOURCES: &[(&str, &str)] = &[
    ("OpenAI for Node.js: 10 minutes, `timeout` on the client or in the request options", "https://github.com/openai/openai-node/blob/master/README.md"),
    ("OpenAI for Node.js: `max_completion_tokens` and `max_tokens` are optional", "https://github.com/openai/openai-node/blob/master/src/resources/chat/completions/completions.ts"),
    ("OpenAI for Node.js: `max_output_tokens` is optional", "https://github.com/openai/openai-node/blob/master/src/resources/responses/responses.ts"),
    ("OpenAI for Node.js: `runTools` stops after 10 requests, `maxChatCompletions`", "https://github.com/openai/openai-node/blob/master/src/lib/AbstractChatCompletionRunner.ts"),
    ("OpenAI for Python: 10 minutes, `timeout`, `with_options`", "https://github.com/openai/openai-python/blob/main/README.md"),
    ("OpenAI for Python: `None` is passed on as no limit, and an HTTP client's own limit holds", "https://github.com/openai/openai-python/blob/main/src/openai/_base_client.py"),
    ("Claude API: `max_tokens` is required", "https://platform.claude.com/docs/en/api/messages/create"),
    ("Anthropic for TypeScript: 10 minutes for each try", "https://platform.claude.com/docs/en/cli-sdks-libraries/sdks/typescript"),
    ("Anthropic for Python: 10 minutes, 5 minutes without data for a stream", "https://platform.claude.com/docs/en/cli-sdks-libraries/sdks/python"),
    ("Anthropic's tool runner: no limit unless `max_iterations` is set", "https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-runner"),
    ("Anthropic's tool runner in TypeScript: `max_iterations`, default no limit", "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/helpers.md"),
    ("Google Gen AI for JavaScript: no time limit by default, `httpOptions.timeout`", "https://github.com/googleapis/js-genai/blob/main/src/_api_client.ts"),
    ("Google Gen AI for JavaScript: `maxOutputTokens` is optional", "https://github.com/googleapis/js-genai/blob/main/src/types.ts"),
    ("Google Gen AI for Python: `timeout` defaults to `None`, `max_output_tokens` is optional", "https://github.com/googleapis/python-genai/blob/main/google/genai/types.py"),
    ("Google Gen AI for Python: no `timeout` is passed on as none", "https://github.com/googleapis/python-genai/blob/main/google/genai/_api_client.py"),
    ("Gemini API: `maxOutputTokens` is optional", "https://ai.google.dev/api/generate-content"),
    ("Mistral for TypeScript: 300000 milliseconds, `timeoutMs`", "https://github.com/mistralai/client-ts/blob/main/src/funcs/chatComplete.ts"),
    ("Mistral for Python: 300000 milliseconds, `timeout_ms`", "https://github.com/mistralai/client-python/blob/main/src/mistralai/client/chat.py"),
    ("Mistral: `max_tokens` is optional", "https://github.com/mistralai/client-python/blob/main/docs/sdks/chat/README.md"),
    ("AI SDK: `maxOutputTokens`, `timeout` and its keys, `abortSignal`", "https://github.com/vercel/ai/blob/main/content/docs/03-ai-sdk-core/25-settings.mdx"),
    ("AI SDK: `stopWhen` defaults to one step", "https://github.com/vercel/ai/blob/main/packages/ai/src/generate-text/generate-text.ts"),
    ("AI SDK: `isLoopFinished` never stops the loop", "https://github.com/vercel/ai/blob/main/packages/ai/src/generate-text/stop-condition.ts"),
    ("AI SDK 4: `maxTokens` and `maxSteps`", "https://github.com/vercel/ai/blob/ai%404.3.16/packages/ai/core/generate-text/generate-text.ts"),
    ("AI SDK: `wrapLanguageModel` returns a model whose settings middleware can fill in", "https://github.com/vercel/ai/blob/main/packages/ai/src/middleware/default-settings-middleware.ts"),
    ("AI SDK, Anthropic: fills in the model's own maximum", "https://github.com/vercel/ai/blob/main/packages/anthropic/src/anthropic-language-model.ts"),
    ("AI SDK, OpenAI: passes `maxOutputTokens` on as it is", "https://github.com/vercel/ai/blob/main/packages/openai/src/responses/openai-responses-language-model.ts"),
    ("AI SDK, Google: passes `maxOutputTokens` on as it is", "https://github.com/vercel/ai/blob/main/packages/google/src/google-language-model.ts"),
    ("AI SDK, Mistral: passes `maxOutputTokens` on as it is", "https://github.com/vercel/ai/blob/main/packages/mistral/src/mistral-chat-language-model.ts"),
    ("LangChain.js, OpenAI: `maxTokens`, `-1` for none, `timeout`", "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-openai/src/types.ts"),
    ("LangChain.js, Anthropic: fills in a limit, `clientOptions`", "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-anthropic/src/chat_models.ts"),
    ("LangChain.js, Google: `maxOutputTokens` is optional", "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-google-genai/src/chat_models.ts"),
    ("LangChain.js, Mistral: `maxTokens` is optional", "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-mistralai/src/chat_models.ts"),
    ("LangChain, OpenAI: `timeout` defaults to `None` and is passed on, async streams have 120 seconds", "https://github.com/langchain-ai/langchain/blob/master/libs/partners/openai/langchain_openai/chat_models/base.py"),
    ("LangChain, Anthropic: `None`, the default, means no timeout", "https://github.com/langchain-ai/langchain/blob/master/libs/partners/anthropic/langchain_anthropic/chat_models.py"),
    ("LangChain, Google: `timeout` defaults to `None` and is not set then", "https://github.com/langchain-ai/langchain-google/blob/main/libs/genai/langchain_google_genai/chat_models.py"),
    ("LangChain, Mistral: `timeout` is 120 seconds, `max_tokens` is optional", "https://github.com/langchain-ai/langchain/blob/master/libs/partners/mistralai/langchain_mistralai/chat_models.py"),
    ("LangChain: `init_chat_model` passes `max_tokens` and `timeout` on", "https://github.com/langchain-ai/langchain/blob/master/libs/langchain_v1/langchain/chat_models/base.py"),
    ("LlamaIndex, OpenAI: `timeout` is 60 seconds, `max_tokens` is optional", "https://github.com/run-llama/llama_index/blob/main/llama-index-integrations/llms/llama-index-llms-openai/llama_index/llms/openai/base.py"),
    ("LlamaIndex, Anthropic: `max_tokens` is 512, `timeout` is `None`", "https://github.com/run-llama/llama_index/blob/main/llama-index-integrations/llms/llama-index-llms-anthropic/llama_index/llms/anthropic/base.py"),
    ("LlamaIndex, Mistral: `max_tokens` is 512, `timeout` is 120 seconds", "https://github.com/run-llama/llama_index/blob/main/llama-index-integrations/llms/llama-index-llms-mistralai/llama_index/llms/mistralai/base.py"),
    ("Requests: no time limit unless one is set", "https://github.com/psf/requests/blob/main/docs/user/advanced.rst"),
    ("HTTPX: 5 seconds, `None` turns it off", "https://github.com/encode/httpx/blob/master/docs/advanced/timeouts.md"),
    ("aiohttp: 5 minutes in all, `None` or `0` turns it off", "https://github.com/aio-libs/aiohttp/blob/master/docs/client_quickstart.rst"),
    ("urllib: the socket's default", "https://github.com/python/cpython/blob/main/Doc/library/urllib.request.rst"),
    ("Python sockets: the default is `None`", "https://github.com/python/cpython/blob/main/Doc/library/socket.rst"),
    ("axios: `0`, which is no time limit", "https://github.com/axios/axios/blob/v1.x/README.md"),
    ("got: no time limit by default", "https://github.com/sindresorhus/got/blob/main/documentation/6-timeout.md"),
    ("ky: 10 seconds, `false` turns it off", "https://github.com/sindresorhus/ky/blob/main/readme.md"),
    ("ofetch: no time limit of its own", "https://github.com/unjs/ofetch/blob/main/README.md"),
    ("Node.js `fetch` is built on undici", "https://github.com/nodejs/node/blob/main/doc/api/globals.md"),
    ("undici: 5 minutes for the headers and between two parts of the answer", "https://github.com/nodejs/undici/blob/main/docs/docs/api/Client.md"),
];
