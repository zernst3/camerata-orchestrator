//! The one table of model SDKs the call-site extractor recognizes (#458): for each SDK, the
//! modules that bind it, its client classes, the methods on a client that call a model, the
//! constructors and functions that name a model themselves, and where the model id sits in the
//! call. Every row names the public reference it was checked against and the date it was
//! checked.
//!
//! The SDKs are the ones stack detection arms the `ai-app` domain on (#370): OpenAI, Anthropic,
//! the Vercel AI SDK, Google (both the Gen AI SDK and the older Generative AI SDK), Mistral, the
//! LangChain model wrappers and LlamaIndex, plus Anthropic's clients for the customer's own cloud
//! (Amazon Bedrock, Google Vertex AI and the other cloud classes the `anthropic` package exports).
//!
//! # Not in the table
//!
//! - Endpoints that are not one of the map's operations (generation, embedding, agent run, image,
//!   speech, transcription, translation, moderation, video, OCR; #836 added image to
//!   moderation, #998 added video and OCR): Mistral's custom `classifiers.classify`, OpenAI's
//!   realtime sessions. The Anthropic SDK has no image, audio, embedding or moderation endpoint
//!   at all. A method a row does not list, called with a `model` key on a client the file
//!   constructs, is still an entry with the operation not determined (#998), so the next
//!   endpoint an SDK adds is never silently dropped. The same holds for a function a row does
//!   not list, exported by a listed module and called with a `model` key (#1025), and for a
//!   class a row does not list, imported from a listed module and constructed with a model
//!   (#1065). An unlisted class reads `model` plus every key the row's listed constructors read,
//!   so LangChain rows read `modelName` and `model_name` too.
//! - Anthropic's `messages.batches.create`: the model sits in each request's `params`, which no
//!   [`ModelArg`] position can express yet.
//! - OpenAI's older `beta.chat.completions.runTools`: the current helpers page names only
//!   `chat.completions.runTools`, which is in the table.
//! - Plain HTTP calls to a model API with no SDK: `model_calls::http` reads them (#723).
//!
//! # Changing the table
//!
//! A new method or SDK is one row. Re-check it against the SDK's own reference (its `api.md`,
//! README or source), set `checked` to the date you did, and add a positive and a negative test
//! in `model_calls/tests`. A row whose shape could not be read from a public page this time says
//! so in [`Checked::NotFetched`], and the coverage statement can show it.

use crate::ai_app::inventory::Operation;

/// The language family a row applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdkLang {
    /// JavaScript and TypeScript.
    Ecma,
    Python,
}

/// Where the model id sits in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelArg {
    /// The option keys (JavaScript, in the object argument) or keyword arguments (Python) that
    /// carry the model id, in the order they are tried.
    pub keys: &'static [&'static str],
    /// JavaScript: the index of the options object. Python: the index of a positional model id,
    /// when the call takes one.
    pub position: Option<usize>,
}

/// The model id in the first options object, under `model`.
const MODEL_KEY: ModelArg = ModelArg {
    keys: &["model"],
    position: Some(0),
};

/// Python: the model id as the keyword `model` only.
const MODEL_KW: ModelArg = ModelArg {
    keys: &["model"],
    position: None,
};

/// LangChain wrappers accept the older `modelName` / `model_name` option as well.
const LANGCHAIN_JS: ModelArg = ModelArg {
    keys: &["model", "modelName"],
    position: Some(0),
};
const LANGCHAIN_PY: ModelArg = ModelArg {
    keys: &["model", "model_name"],
    position: None,
};

/// The option keys a class the row does not list reads as the model (#1065): `model` plus the
/// union of the keys every listed constructor of the row reads. A row whose listed constructor
/// reads only `model_name` (`google.generativeai`) still reads `model` on an unlisted class, as
/// does a row with no listed constructor.
pub(crate) fn unlisted_class_model_keys(sdk: &Sdk) -> Vec<&'static str> {
    let mut keys = vec!["model"];
    for shape in sdk.constructors {
        for &key in shape.model.keys {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

/// The model position of a method the table does not list (#998), read like a listed method's:
/// the `model` key of the options object at each index (JavaScript), or the `model` keyword
/// (Python). Its operation is never read: the caller says it is not determined.
pub(crate) const UNLISTED_ECMA: [Shape; 3] = [unlisted_at(0), unlisted_at(1), unlisted_at(2)];
pub(crate) const UNLISTED_PYTHON: Shape = Shape {
    name: "",
    operation: None,
    model: MODEL_KW,
};

const fn unlisted_at(position: usize) -> Shape {
    Shape {
        name: "",
        operation: None,
        model: ModelArg {
            keys: &["model"],
            position: Some(position),
        },
    }
}

/// A call that names a model: a method path on a client, or the name of a constructor or
/// function exported by the SDK's module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// A dotted method path (`chat.completions.create`) or an exported name (`ChatOpenAI`).
    pub name: &'static str,
    /// `None` when the call makes a model object whose operation is chosen later.
    pub operation: Option<Operation>,
    pub model: ModelArg,
}

const fn generation(name: &'static str, model: ModelArg) -> Shape {
    Shape {
        name,
        operation: Some(Operation::Generation),
        model,
    }
}

const fn embedding(name: &'static str, model: ModelArg) -> Shape {
    Shape {
        name,
        operation: Some(Operation::Embedding),
        model,
    }
}

const fn kind(name: &'static str, operation: Operation, model: ModelArg) -> Shape {
    Shape {
        name,
        operation: Some(operation),
        model,
    }
}

const fn image(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Image, model)
}

const fn speech(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Speech, model)
}

const fn transcription(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Transcription, model)
}

const fn translation(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Translation, model)
}

const fn moderation(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Moderation, model)
}

const fn video(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Video, model)
}

const fn ocr(name: &'static str, model: ModelArg) -> Shape {
    kind(name, Operation::Ocr, model)
}

const fn agent_run(name: &'static str, model: ModelArg) -> Shape {
    Shape {
        name,
        operation: Some(Operation::AgentRun),
        model,
    }
}

/// A client class. `hosted` marks a class that reaches the model through the customer's own
/// cloud deployment (Azure, Amazon Bedrock, Google Vertex AI), where the provider is not settled
/// by the class alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Client {
    /// The exported name; `default` for a default export.
    pub name: &'static str,
    /// The class's own name, which a reason shows (`AnthropicBedrock` for its default export).
    pub class: &'static str,
    pub hosted: bool,
}

const fn client(name: &'static str) -> Client {
    Client {
        name,
        class: name,
        hosted: false,
    }
}

const fn hosted(name: &'static str) -> Client {
    Client {
        name,
        class: name,
        hosted: true,
    }
}

/// A hosted class that is also the module's default export.
const fn hosted_default(class: &'static str) -> Client {
    Client {
        name: "default",
        class,
        hosted: true,
    }
}

/// How a row was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// Read from the named public page on this date.
    Fetched {
        date: &'static str,
        source: &'static str,
    },
    /// The page could not be read when the row was written; the row follows the SDK's published
    /// examples as last known, and the reason says what is missing.
    NotFetched {
        date: &'static str,
        reason: &'static str,
    },
}

/// One SDK in one language.
#[derive(Debug, Clone, Copy)]
pub struct Sdk {
    pub lang: SdkLang,
    /// The import specifiers (JavaScript) or module paths (Python) that bind it. The first is the
    /// library an entry shows when the call is recognized by its shape alone.
    pub modules: &'static [&'static str],
    /// The provider, in lowercase. `None` when the provider comes from the call (the Vercel AI
    /// SDK's provider functions, LangChain's `init_chat_model`).
    pub provider: Option<&'static str>,
    pub clients: &'static [Client],
    /// Methods on a client (or, with [`Sdk::module_client`], on the module itself).
    pub methods: &'static [Shape],
    /// Constructors that name a model (a LangChain chat model, a LlamaIndex LLM).
    pub constructors: &'static [Shape],
    /// Functions exported by the module that call a model (`generateText`).
    pub functions: &'static [Shape],
    /// Vercel AI SDK provider functions (`openai("model")`, `openai.chat("model")`) and the
    /// factories that make one (`createOpenAI`).
    pub provider_functions: &'static [&'static str],
    pub provider_factories: &'static [&'static str],
    /// Python: the module itself works as a client (`openai.chat.completions.create`).
    pub module_client: bool,
    /// How the row was checked. The table tests read it today; the coverage statement (#725)
    /// is meant to list the rows a human must still check against current docs.
    #[cfg_attr(not(test), allow(dead_code))]
    pub checked: Checked,
    /// Further pages read for names the main page does not show (a client class or a method).
    #[cfg_attr(not(test), allow(dead_code))]
    pub also: &'static [Checked],
}

const NONE: &[Shape] = &[];
const NO_CLIENTS: &[Client] = &[];
const NO_NAMES: &[&str] = &[];

const fn sdk(lang: SdkLang, modules: &'static [&'static str], checked: Checked) -> Sdk {
    Sdk {
        lang,
        modules,
        provider: None,
        clients: NO_CLIENTS,
        methods: NONE,
        constructors: NONE,
        functions: NONE,
        provider_functions: NO_NAMES,
        provider_factories: NO_NAMES,
        module_client: false,
        checked,
        also: &[],
    }
}

/// The date the first rows were checked.
const CHECKED_ON: &str = "2026-12-06";
/// The date the rows the round 1 review named were checked again, each against its own page.
const RECHECKED_ON: &str = "2026-12-07";

/// The date the rows for the image, audio and moderation endpoints (#836) and the legacy
/// completions of the cloud clients (#872) were checked, each against its own page.
const THIRD_CHECKED_ON: &str = "2026-12-10";

/// The date the `@ai-sdk/rsc` row (#1069) was checked, against its own source.
const FOURTH_CHECKED_ON: &str = "2026-12-12";

/// The date the row for the AI SDK's OpenAI-compatible provider was checked, with the gateways
/// of #723.
const GATEWAYS_CHECKED_ON: &str = "2026-12-22";

/// Every date a row was checked on. A row's date is one of these.
#[cfg(test)]
pub const CHECK_DATES: &[&str] = &[
    CHECKED_ON,
    RECHECKED_ON,
    THIRD_CHECKED_ON,
    FOURTH_CHECKED_ON,
    GATEWAYS_CHECKED_ON,
];

const fn checked_again(source: &'static str) -> Checked {
    Checked::Fetched {
        date: THIRD_CHECKED_ON,
        source,
    }
}

/// The main SDK's changelog: its Text Completions entries (deprecated, still shipped) up to
/// 0.137.0, the last release below 1.0.0.
const ANTHROPIC_TS_CHANGELOG: Checked =
    checked_again("https://github.com/anthropics/anthropic-sdk-typescript/blob/main/CHANGELOG.md");

const fn checked_fourth(source: &'static str) -> Checked {
    Checked::Fetched {
        date: FOURTH_CHECKED_ON,
        source,
    }
}

const fn fetched(source: &'static str) -> Checked {
    Checked::Fetched {
        date: CHECKED_ON,
        source,
    }
}

const fn refetched(source: &'static str) -> Checked {
    Checked::Fetched {
        date: RECHECKED_ON,
        source,
    }
}

// ── OpenAI ──────────────────────────────────────────────────────────────────────────────────

const OPENAI_JS_METHODS: &[Shape] = &[
    generation("chat.completions.create", MODEL_KEY),
    generation("chat.completions.parse", MODEL_KEY),
    generation("chat.completions.stream", MODEL_KEY),
    generation("beta.chat.completions.parse", MODEL_KEY),
    generation("beta.chat.completions.stream", MODEL_KEY),
    generation("responses.create", MODEL_KEY),
    generation("responses.parse", MODEL_KEY),
    generation("responses.stream", MODEL_KEY),
    generation("completions.create", MODEL_KEY),
    embedding("embeddings.create", MODEL_KEY),
    // On the SDK's helpers page (the row's `also`): a loop of model calls that runs tools.
    agent_run("chat.completions.runTools", MODEL_KEY),
    // The Images, Audio and Moderations sections of `api.md` (#836).
    image("images.generate", MODEL_KEY),
    image("images.edit", MODEL_KEY),
    image("images.createVariation", MODEL_KEY),
    speech("audio.speech.create", MODEL_KEY),
    transcription("audio.transcriptions.create", MODEL_KEY),
    translation("audio.translations.create", MODEL_KEY),
    moderation("moderations.create", MODEL_KEY),
    // The Videos section of `api.md` (#998): only `create` takes a model.
    video("videos.create", MODEL_KEY),
];

const OPENAI_PY_METHODS: &[Shape] = &[
    generation("chat.completions.create", MODEL_KW),
    generation("chat.completions.parse", MODEL_KW),
    generation("chat.completions.stream", MODEL_KW),
    generation("beta.chat.completions.parse", MODEL_KW),
    generation("beta.chat.completions.stream", MODEL_KW),
    generation("responses.create", MODEL_KW),
    generation("responses.parse", MODEL_KW),
    generation("responses.stream", MODEL_KW),
    generation("completions.create", MODEL_KW),
    embedding("embeddings.create", MODEL_KW),
    // The Images, Audio and Moderations sections of `api.md` (#836).
    image("images.generate", MODEL_KW),
    image("images.edit", MODEL_KW),
    image("images.create_variation", MODEL_KW),
    speech("audio.speech.create", MODEL_KW),
    transcription("audio.transcriptions.create", MODEL_KW),
    translation("audio.translations.create", MODEL_KW),
    moderation("moderations.create", MODEL_KW),
    // The Videos section of `api.md` (#998): `create` and its polling helper take a model.
    video("videos.create", MODEL_KW),
    video("videos.create_and_poll", MODEL_KW),
];

// ── Anthropic ───────────────────────────────────────────────────────────────────────────────

const ANTHROPIC_JS_METHODS: &[Shape] = &[
    generation("messages.create", MODEL_KEY),
    generation("messages.stream", MODEL_KEY),
    generation("messages.parse", MODEL_KEY),
    generation("beta.messages.create", MODEL_KEY),
    generation("beta.messages.stream", MODEL_KEY),
    generation("beta.messages.parse", MODEL_KEY),
    agent_run("messages.toolRunner", MODEL_KEY),
    agent_run("beta.messages.toolRunner", MODEL_KEY),
    generation("completions.create", MODEL_KEY),
];

/// The Bedrock (with its Mantle client) and Vertex clients of the JavaScript SDK extend
/// `BaseAnthropic` and carry the main SDK's `messages` and `beta` resources (their `client.ts`),
/// with no `completions`.
const ANTHROPIC_HOSTED_JS_METHODS: &[Shape] = &[
    generation("messages.create", MODEL_KEY),
    generation("messages.stream", MODEL_KEY),
    generation("messages.parse", MODEL_KEY),
    generation("beta.messages.create", MODEL_KEY),
    generation("beta.messages.stream", MODEL_KEY),
    generation("beta.messages.parse", MODEL_KEY),
    agent_run("messages.toolRunner", MODEL_KEY),
    agent_run("beta.messages.toolRunner", MODEL_KEY),
];

/// The AWS, Foundry and Google Cloud clients extend `Anthropic` itself (`export class AnthropicAws
/// extends Anthropic` in their `client.ts`), so they keep every resource of the installed
/// `@anthropic-ai/sdk` they do not override. Below 1.0.0 that SDK has the legacy Text Completions
/// resource (`completions`; the 0.137.0 package ships `resources/completions.js`, 1.0.0 does
/// not), and the 0.x releases of these packages require it (`>=0.50.3 <1` and later `<1` ranges
/// in their npm metadata, read 2026-12-10). Foundry overrides `messages` and `beta` without
/// their `batches` and sets `models` to `undefined`; none of those are in the table.
const ANTHROPIC_EXTENDED_JS_METHODS: &[Shape] = &[
    generation("messages.create", MODEL_KEY),
    generation("messages.stream", MODEL_KEY),
    generation("messages.parse", MODEL_KEY),
    generation("beta.messages.create", MODEL_KEY),
    generation("beta.messages.stream", MODEL_KEY),
    generation("beta.messages.parse", MODEL_KEY),
    agent_run("messages.toolRunner", MODEL_KEY),
    agent_run("beta.messages.toolRunner", MODEL_KEY),
    generation("completions.create", MODEL_KEY),
];

const ANTHROPIC_PY_METHODS: &[Shape] = &[
    generation("messages.create", MODEL_KW),
    generation("messages.stream", MODEL_KW),
    generation("messages.parse", MODEL_KW),
    generation("beta.messages.create", MODEL_KW),
    generation("beta.messages.stream", MODEL_KW),
    generation("beta.messages.parse", MODEL_KW),
    agent_run("beta.messages.tool_runner", MODEL_KW),
    generation("completions.create", MODEL_KW),
];

// ── Google ──────────────────────────────────────────────────────────────────────────────────

const GOOGLE_GENAI_JS_METHODS: &[Shape] = &[
    generation("models.generateContent", MODEL_KEY),
    generation("models.generateContentStream", MODEL_KEY),
    embedding("models.embedContent", MODEL_KEY),
    generation("chats.create", MODEL_KEY),
    generation("interactions.create", MODEL_KEY),
    // The image methods of `Models` in `src/models.ts` (#836).
    image("models.generateImages", MODEL_KEY),
    image("models.editImage", MODEL_KEY),
    image("models.upscaleImage", MODEL_KEY),
    image("models.recontextImage", MODEL_KEY),
    image("models.segmentImage", MODEL_KEY),
    // `generateVideos` of `Models` in `src/models.ts` (#998).
    video("models.generateVideos", MODEL_KEY),
];

const GOOGLE_GENAI_PY_METHODS: &[Shape] = &[
    generation("models.generate_content", MODEL_KW),
    generation("models.generate_content_stream", MODEL_KW),
    embedding("models.embed_content", MODEL_KW),
    generation("chats.create", MODEL_KW),
    generation("interactions.create", MODEL_KW),
    generation("aio.models.generate_content", MODEL_KW),
    generation("aio.models.generate_content_stream", MODEL_KW),
    embedding("aio.models.embed_content", MODEL_KW),
    generation("aio.chats.create", MODEL_KW),
    // The image methods of `Models` and `AsyncModels` in `google/genai/models.py` (#836).
    image("models.generate_images", MODEL_KW),
    image("models.edit_image", MODEL_KW),
    image("models.upscale_image", MODEL_KW),
    image("models.recontext_image", MODEL_KW),
    image("models.segment_image", MODEL_KW),
    image("aio.models.generate_images", MODEL_KW),
    image("aio.models.edit_image", MODEL_KW),
    image("aio.models.upscale_image", MODEL_KW),
    image("aio.models.recontext_image", MODEL_KW),
    image("aio.models.segment_image", MODEL_KW),
    // `generate_videos` of `Models` and `AsyncModels` in `google/genai/models.py` (#998).
    video("models.generate_videos", MODEL_KW),
    video("aio.models.generate_videos", MODEL_KW),
];

/// The older JavaScript SDK makes a model object; the operation is the method called on it.
const GOOGLE_GENERATIVE_JS_METHODS: &[Shape] = &[Shape {
    name: "getGenerativeModel",
    operation: None,
    model: MODEL_KEY,
}];

// ── Mistral ─────────────────────────────────────────────────────────────────────────────────

const MISTRAL_JS_METHODS: &[Shape] = &[
    generation("chat.complete", MODEL_KEY),
    generation("chat.stream", MODEL_KEY),
    generation("fim.complete", MODEL_KEY),
    generation("fim.stream", MODEL_KEY),
    embedding("embeddings.create", MODEL_KEY),
    // The Audio.Speech, Audio.Transcriptions and Classifiers pages of the SDK's docs (#836).
    speech("audio.speech.complete", MODEL_KEY),
    transcription("audio.transcriptions.complete", MODEL_KEY),
    transcription("audio.transcriptions.stream", MODEL_KEY),
    moderation("classifiers.moderate", MODEL_KEY),
    moderation("classifiers.moderateChat", MODEL_KEY),
    // The Ocr page of the SDK's docs (#998).
    ocr("ocr.process", MODEL_KEY),
];

const MISTRAL_PY_METHODS: &[Shape] = &[
    generation("chat.complete", MODEL_KW),
    generation("chat.complete_async", MODEL_KW),
    generation("chat.stream", MODEL_KW),
    generation("chat.stream_async", MODEL_KW),
    generation("fim.complete", MODEL_KW),
    generation("fim.complete_async", MODEL_KW),
    generation("fim.stream", MODEL_KW),
    generation("fim.stream_async", MODEL_KW),
    embedding("embeddings.create", MODEL_KW),
    embedding("embeddings.create_async", MODEL_KW),
    // The Audio.Speech, Audio.Transcriptions and Classifiers pages of the SDK's docs, and the
    // `_async` twins in its source (#836).
    speech("audio.speech.complete", MODEL_KW),
    speech("audio.speech.complete_async", MODEL_KW),
    transcription("audio.transcriptions.complete", MODEL_KW),
    transcription("audio.transcriptions.complete_async", MODEL_KW),
    transcription("audio.transcriptions.stream", MODEL_KW),
    transcription("audio.transcriptions.stream_async", MODEL_KW),
    moderation("classifiers.moderate", MODEL_KW),
    moderation("classifiers.moderate_async", MODEL_KW),
    moderation("classifiers.moderate_chat", MODEL_KW),
    moderation("classifiers.moderate_chat_async", MODEL_KW),
    // The Ocr page of the SDK's docs and its `_async` twin in the source (#998).
    ocr("ocr.process", MODEL_KW),
    ocr("ocr.process_async", MODEL_KW),
];

/// Every SDK the extractor recognizes. Read through [`sdks`].
const SDKS: &[Sdk] = &[
    // OpenAI, JavaScript.
    Sdk {
        provider: Some("openai"),
        clients: &[client("default"), client("OpenAI"), hosted("AzureOpenAI")],
        methods: OPENAI_JS_METHODS,
        also: &[
            refetched("https://github.com/openai/openai-node/blob/master/docs/helpers.md"),
            checked_again("https://github.com/openai/openai-node/blob/master/api.md"),
            checked_again("https://github.com/openai/openai-node/blob/master/src/resources/videos.ts"),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["openai", "@openai/openai"],
            fetched("https://github.com/openai/openai-node/blob/master/api.md"),
        )
    },
    // OpenAI, Python.
    Sdk {
        provider: Some("openai"),
        clients: &[
            client("OpenAI"),
            client("AsyncOpenAI"),
            hosted("AzureOpenAI"),
            hosted("AsyncAzureOpenAI"),
        ],
        methods: OPENAI_PY_METHODS,
        module_client: true,
        also: &[checked_again(
            "https://github.com/openai/openai-python/blob/main/api.md",
        )],
        ..sdk(
            SdkLang::Python,
            &["openai"],
            fetched("https://github.com/openai/openai-python/blob/main/api.md"),
        )
    },
    // Anthropic, JavaScript.
    Sdk {
        provider: Some("anthropic"),
        clients: &[client("default"), client("Anthropic")],
        methods: ANTHROPIC_JS_METHODS,
        ..sdk(
            SdkLang::Ecma,
            &["@anthropic-ai/sdk"],
            fetched("https://github.com/anthropics/anthropic-sdk-typescript/blob/main/api.md"),
        )
    },
    // Anthropic on Amazon Bedrock (with its Mantle client), Google Vertex AI, the Anthropic AWS API,
    // Microsoft Foundry and Claude on Google Cloud, JavaScript: one package each.
    Sdk {
        provider: Some("anthropic"),
        clients: &[
            hosted_default("AnthropicBedrock"),
            hosted("AnthropicBedrock"),
            hosted("AnthropicBedrockMantle"),
        ],
        methods: ANTHROPIC_HOSTED_JS_METHODS,
        also: &[
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/bedrock-sdk/README.md",
            ),
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/bedrock-sdk/src/mantle-client.ts",
            ),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@anthropic-ai/bedrock-sdk"],
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/bedrock-sdk/src/client.ts",
            ),
        )
    },
    Sdk {
        provider: Some("anthropic"),
        clients: &[hosted_default("AnthropicVertex"), hosted("AnthropicVertex")],
        methods: ANTHROPIC_HOSTED_JS_METHODS,
        also: &[refetched(
            "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/vertex-sdk/README.md",
        )],
        ..sdk(
            SdkLang::Ecma,
            &["@anthropic-ai/vertex-sdk"],
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/vertex-sdk/src/client.ts",
            ),
        )
    },
    Sdk {
        provider: Some("anthropic"),
        clients: &[hosted_default("AnthropicAws"), hosted("AnthropicAws")],
        methods: ANTHROPIC_EXTENDED_JS_METHODS,
        also: &[
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/aws-sdk/src/index.ts",
            ),
            ANTHROPIC_TS_CHANGELOG,
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@anthropic-ai/aws-sdk"],
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/aws-sdk/src/client.ts",
            ),
        )
    },
    Sdk {
        provider: Some("anthropic"),
        clients: &[hosted_default("AnthropicFoundry"), hosted("AnthropicFoundry")],
        methods: ANTHROPIC_EXTENDED_JS_METHODS,
        also: &[
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/foundry-sdk/src/index.ts",
            ),
            ANTHROPIC_TS_CHANGELOG,
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@anthropic-ai/foundry-sdk"],
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/foundry-sdk/src/client.ts",
            ),
        )
    },
    Sdk {
        provider: Some("anthropic"),
        clients: &[hosted_default("AnthropicGoogleCloud"), hosted("AnthropicGoogleCloud")],
        methods: ANTHROPIC_EXTENDED_JS_METHODS,
        also: &[
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/google-cloud-sdk/src/index.ts",
            ),
            ANTHROPIC_TS_CHANGELOG,
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@anthropic-ai/google-cloud-sdk"],
            refetched(
                "https://github.com/anthropics/anthropic-sdk-typescript/blob/main/packages/google-cloud-sdk/src/client.ts",
            ),
        )
    },
    // Anthropic, Python. The cloud classes are exported by the package itself (its
    // `__init__.py`, the row's `also`) and reach Claude through the customer's own cloud.
    Sdk {
        provider: Some("anthropic"),
        clients: &[
            client("Anthropic"),
            client("AsyncAnthropic"),
            hosted("AnthropicBedrock"),
            hosted("AsyncAnthropicBedrock"),
            hosted("AnthropicBedrockMantle"),
            hosted("AsyncAnthropicBedrockMantle"),
            hosted("AnthropicVertex"),
            hosted("AsyncAnthropicVertex"),
            hosted("AnthropicAWS"),
            hosted("AsyncAnthropicAWS"),
            hosted("AnthropicFoundry"),
            hosted("AsyncAnthropicFoundry"),
            hosted("AnthropicGoogleCloud"),
            hosted("AsyncAnthropicGoogleCloud"),
        ],
        methods: ANTHROPIC_PY_METHODS,
        also: &[refetched(
            "https://github.com/anthropics/anthropic-sdk-python/blob/main/src/anthropic/__init__.py",
        )],
        ..sdk(
            SdkLang::Python,
            &["anthropic"],
            fetched("https://github.com/anthropics/anthropic-sdk-python/blob/main/api.md"),
        )
    },
    // Google Gen AI SDK, JavaScript.
    Sdk {
        provider: Some("google"),
        clients: &[client("GoogleGenAI")],
        methods: GOOGLE_GENAI_JS_METHODS,
        also: &[checked_again(
            "https://github.com/googleapis/js-genai/blob/main/src/models.ts",
        )],
        ..sdk(
            SdkLang::Ecma,
            &["@google/genai"],
            fetched("https://github.com/googleapis/js-genai/blob/main/README.md"),
        )
    },
    // Google Gen AI SDK, Python.
    Sdk {
        provider: Some("google"),
        clients: &[client("Client")],
        methods: GOOGLE_GENAI_PY_METHODS,
        also: &[checked_again(
            "https://github.com/googleapis/python-genai/blob/main/google/genai/models.py",
        )],
        ..sdk(
            SdkLang::Python,
            &["google.genai"],
            fetched("https://github.com/googleapis/python-genai/blob/main/README.md"),
        )
    },
    // Google Generative AI SDK (deprecated, still in use), JavaScript.
    Sdk {
        provider: Some("google"),
        clients: &[client("GoogleGenerativeAI")],
        methods: GOOGLE_GENERATIVE_JS_METHODS,
        ..sdk(
            SdkLang::Ecma,
            &["@google/generative-ai"],
            Checked::NotFetched {
                date: CHECKED_ON,
                reason: "the repo now holds only a deprecation notice; the shape follows the \
                         SDK's last published examples",
            },
        )
    },
    // Google Generative AI SDK (deprecated, still in use), Python.
    Sdk {
        provider: Some("google"),
        constructors: &[generation(
            "GenerativeModel",
            ModelArg {
                keys: &["model_name"],
                position: Some(0),
            },
        )],
        functions: &[
            embedding("embed_content", MODEL_KW),
            embedding("embed_content_async", MODEL_KW),
        ],
        ..sdk(
            SdkLang::Python,
            &["google.generativeai"],
            fetched(
                "https://github.com/google-gemini/deprecated-generative-ai-python/blob/main/google/generativeai/__init__.py",
            ),
        )
    },
    // Mistral, JavaScript.
    Sdk {
        provider: Some("mistral"),
        clients: &[client("Mistral")],
        methods: MISTRAL_JS_METHODS,
        also: &[
            checked_again("https://github.com/mistralai/client-ts/blob/main/docs/sdks/speech/README.md"),
            checked_again(
                "https://github.com/mistralai/client-ts/blob/main/docs/sdks/transcriptions/README.md",
            ),
            checked_again(
                "https://github.com/mistralai/client-ts/blob/main/docs/sdks/classifiers/README.md",
            ),
            checked_again("https://github.com/mistralai/client-ts/blob/main/docs/sdks/ocr/README.md"),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@mistralai/mistralai"],
            fetched("https://github.com/mistralai/client-ts/blob/main/README.md"),
        )
    },
    // Mistral, Python.
    Sdk {
        provider: Some("mistral"),
        clients: &[client("Mistral")],
        methods: MISTRAL_PY_METHODS,
        also: &[
            checked_again(
                "https://github.com/mistralai/client-python/blob/main/docs/sdks/speech/README.md",
            ),
            checked_again(
                "https://github.com/mistralai/client-python/blob/main/docs/sdks/transcriptions/README.md",
            ),
            checked_again(
                "https://github.com/mistralai/client-python/blob/main/docs/sdks/classifiers/README.md",
            ),
            checked_again(
                "https://github.com/mistralai/client-python/blob/main/src/mistralai/client/classifiers.py",
            ),
            checked_again(
                "https://github.com/mistralai/client-python/blob/main/docs/sdks/ocr/README.md",
            ),
            checked_again(
                "https://github.com/mistralai/client-python/blob/main/src/mistralai/client/ocr.py",
            ),
        ],
        ..sdk(
            SdkLang::Python,
            &["mistralai"],
            fetched("https://github.com/mistralai/client-python/blob/main/README.md"),
        )
    },
    // Vercel AI SDK: the functions that call a model. The provider comes from the model value.
    Sdk {
        functions: &[
            generation("generateText", MODEL_KEY),
            generation("streamText", MODEL_KEY),
            generation("generateObject", MODEL_KEY),
            generation("streamObject", MODEL_KEY),
            embedding("embed", MODEL_KEY),
            embedding("embedMany", MODEL_KEY),
            // Image, speech and transcription (#836): each directory's `index.ts` exports the
            // current name and the `experimental_` name earlier releases used, which the 4.x,
            // 5.x and 6.x packages on npm also export.
            image("generateImage", MODEL_KEY),
            image("experimental_generateImage", MODEL_KEY),
            speech("generateSpeech", MODEL_KEY),
            speech("experimental_generateSpeech", MODEL_KEY),
            speech("experimental_streamSpeech", MODEL_KEY),
            transcription("transcribe", MODEL_KEY),
            transcription("experimental_transcribe", MODEL_KEY),
            transcription("streamTranscription", MODEL_KEY),
            transcription("experimental_streamTranscribe", MODEL_KEY),
            // Video (#998): `generate-video/index.ts` exports only the `experimental_` names.
            // `experimental_getVideoStatus` polls a job the start call made, so it is not one.
            video("experimental_generateVideo", MODEL_KEY),
            video("experimental_startVideo", MODEL_KEY),
        ],
        also: &[
            checked_again(
                "https://github.com/vercel/ai/blob/main/packages/ai/src/generate-image/index.ts",
            ),
            checked_again(
                "https://github.com/vercel/ai/blob/main/packages/ai/src/generate-speech/index.ts",
            ),
            checked_again(
                "https://github.com/vercel/ai/blob/main/packages/ai/src/transcribe/index.ts",
            ),
            checked_again(
                "https://github.com/vercel/ai/blob/main/packages/ai/src/generate-video/index.ts",
            ),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["ai"],
            fetched("https://github.com/vercel/ai/blob/main/packages/ai/README.md"),
        )
    },
    // Vercel AI SDK, React Server Components (#1069): from AI SDK 5.0 `streamUI` ships from its
    // own package (the package's changelog, `1.0.0-canary.2`: "extract to separate package")
    // and the `ai/rsc` subpath is gone. `src/index.ts` exports `streamUI` beside state,
    // streamable-value and hook functions that call no model; `stream-ui/stream-ui.tsx` takes
    // the model as the `model` key of its options object. Client code on AI SDK 4.x still
    // imports `ai/rsc`, which the `ai` row reads as an unlisted function (#1025).
    Sdk {
        functions: &[generation("streamUI", MODEL_KEY)],
        also: &[checked_fourth(
            "https://github.com/vercel/ai/blob/main/packages/rsc/src/stream-ui/stream-ui.tsx",
        )],
        ..sdk(
            SdkLang::Ecma,
            &["@ai-sdk/rsc"],
            checked_fourth("https://github.com/vercel/ai/blob/main/packages/rsc/src/index.ts"),
        )
    },
    // Vercel AI SDK provider packages: `openai("model")` names the model and the provider. Each
    // row is read from its own package's `src/index.ts`, which exports the function and the
    // factory.
    Sdk {
        provider: Some("openai"),
        provider_functions: &["openai"],
        provider_factories: &["createOpenAI"],
        ..sdk(
            SdkLang::Ecma,
            &["@ai-sdk/openai"],
            refetched("https://github.com/vercel/ai/blob/main/packages/openai/src/index.ts"),
        )
    },
    // The AI SDK's provider for any service that copies OpenAI's API: the address the factory is
    // given says who runs it, such as an app builder's model gateway.
    Sdk {
        provider_factories: &["createOpenAICompatible"],
        ..sdk(
            SdkLang::Ecma,
            &["@ai-sdk/openai-compatible"],
            Checked::Fetched {
                date: GATEWAYS_CHECKED_ON,
                source: "https://github.com/vercel/ai/blob/main/packages/openai-compatible/src/index.ts",
            },
        )
    },
    Sdk {
        provider: Some("anthropic"),
        provider_functions: &["anthropic"],
        provider_factories: &["createAnthropic"],
        ..sdk(
            SdkLang::Ecma,
            &["@ai-sdk/anthropic"],
            refetched("https://github.com/vercel/ai/blob/main/packages/anthropic/src/index.ts"),
        )
    },
    Sdk {
        provider: Some("google"),
        provider_functions: &["google"],
        // `createGoogleGenerativeAI` is kept by the package as a deprecated name.
        provider_factories: &["createGoogle", "createGoogleGenerativeAI"],
        ..sdk(
            SdkLang::Ecma,
            &["@ai-sdk/google"],
            refetched("https://github.com/vercel/ai/blob/main/packages/google/src/index.ts"),
        )
    },
    Sdk {
        provider: Some("mistral"),
        provider_functions: &["mistral"],
        provider_factories: &["createMistral"],
        ..sdk(
            SdkLang::Ecma,
            &["@ai-sdk/mistral"],
            refetched("https://github.com/vercel/ai/blob/main/packages/mistral/src/index.ts"),
        )
    },
    // LangChain model wrappers, JavaScript: the constructor names the model.
    Sdk {
        provider: Some("openai"),
        constructors: &[
            generation("ChatOpenAI", LANGCHAIN_JS),
            embedding("OpenAIEmbeddings", LANGCHAIN_JS),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@langchain/openai"],
            fetched(
                "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-openai/README.md",
            ),
        )
    },
    Sdk {
        provider: Some("anthropic"),
        constructors: &[generation("ChatAnthropic", LANGCHAIN_JS)],
        ..sdk(
            SdkLang::Ecma,
            &["@langchain/anthropic"],
            refetched(
                "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-anthropic/README.md",
            ),
        )
    },
    Sdk {
        provider: Some("google"),
        constructors: &[
            generation("ChatGoogleGenerativeAI", LANGCHAIN_JS),
            embedding("GoogleGenerativeAIEmbeddings", LANGCHAIN_JS),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@langchain/google-genai"],
            refetched(
                "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-google-genai/README.md",
            ),
        )
    },
    Sdk {
        provider: Some("mistral"),
        constructors: &[
            generation("ChatMistralAI", LANGCHAIN_JS),
            embedding("MistralAIEmbeddings", LANGCHAIN_JS),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["@langchain/mistralai"],
            refetched(
                "https://github.com/langchain-ai/langchainjs/blob/main/libs/providers/langchain-mistralai/README.md",
            ),
        )
    },
    // LangChain model wrappers, Python.
    Sdk {
        provider: Some("openai"),
        constructors: &[
            generation("ChatOpenAI", LANGCHAIN_PY),
            embedding("OpenAIEmbeddings", LANGCHAIN_PY),
        ],
        ..sdk(
            SdkLang::Python,
            &["langchain_openai"],
            fetched(
                "https://github.com/langchain-ai/langchain/blob/master/libs/partners/openai/langchain_openai/chat_models/base.py",
            ),
        )
    },
    Sdk {
        provider: Some("anthropic"),
        constructors: &[generation("ChatAnthropic", LANGCHAIN_PY)],
        ..sdk(
            SdkLang::Python,
            &["langchain_anthropic"],
            fetched(
                "https://github.com/langchain-ai/langchain/blob/master/libs/partners/anthropic/langchain_anthropic/chat_models.py",
            ),
        )
    },
    Sdk {
        provider: Some("google"),
        constructors: &[
            generation("ChatGoogleGenerativeAI", LANGCHAIN_PY),
            embedding("GoogleGenerativeAIEmbeddings", LANGCHAIN_PY),
        ],
        ..sdk(
            SdkLang::Python,
            &["langchain_google_genai"],
            Checked::NotFetched {
                date: CHECKED_ON,
                reason: "the package lives outside the main LangChain repo; the shape follows \
                         the partner package convention read from langchain_openai",
            },
        )
    },
    Sdk {
        provider: Some("mistral"),
        constructors: &[
            generation("ChatMistralAI", LANGCHAIN_PY),
            embedding("MistralAIEmbeddings", LANGCHAIN_PY),
        ],
        ..sdk(
            SdkLang::Python,
            &["langchain_mistralai"],
            Checked::NotFetched {
                date: CHECKED_ON,
                reason: "the shape follows the partner package convention read from \
                         langchain_openai",
            },
        )
    },
    // LangChain's provider-neutral constructor: the provider is a keyword or the model prefix.
    Sdk {
        functions: &[generation(
            "init_chat_model",
            ModelArg {
                keys: &["model"],
                position: Some(0),
            },
        )],
        ..sdk(
            SdkLang::Python,
            &["langchain.chat_models"],
            refetched(LANGCHAIN_CHAT_MODELS_BASE),
        )
    },
    // LlamaIndex, Python: one integration package per provider.
    Sdk {
        provider: Some("openai"),
        constructors: &[generation("OpenAI", MODEL_KW)],
        ..sdk(
            SdkLang::Python,
            &["llama_index.llms.openai"],
            fetched(
                "https://github.com/run-llama/llama_index/blob/main/llama-index-integrations/llms/llama-index-llms-openai/README.md",
            ),
        )
    },
    Sdk {
        provider: Some("openai"),
        constructors: &[embedding("OpenAIEmbedding", MODEL_KW)],
        ..sdk(
            SdkLang::Python,
            &["llama_index.embeddings.openai"],
            NOT_FETCHED_LLAMA_PY,
        )
    },
    Sdk {
        provider: Some("anthropic"),
        constructors: &[generation("Anthropic", MODEL_KW)],
        ..sdk(
            SdkLang::Python,
            &["llama_index.llms.anthropic"],
            NOT_FETCHED_LLAMA_PY,
        )
    },
    Sdk {
        provider: Some("google"),
        constructors: &[generation("GoogleGenAI", MODEL_KW)],
        ..sdk(
            SdkLang::Python,
            &["llama_index.llms.google_genai"],
            NOT_FETCHED_LLAMA_PY,
        )
    },
    Sdk {
        provider: Some("mistral"),
        constructors: &[generation("MistralAI", MODEL_KW)],
        ..sdk(
            SdkLang::Python,
            &["llama_index.llms.mistralai"],
            NOT_FETCHED_LLAMA_PY,
        )
    },
    // LlamaIndex, JavaScript (LlamaIndex.TS, deprecated upstream, still published).
    Sdk {
        provider: Some("openai"),
        constructors: &[
            generation("OpenAI", MODEL_KEY),
            embedding("OpenAIEmbedding", MODEL_KEY),
        ],
        ..sdk(
            SdkLang::Ecma,
            &["llamaindex", "@llamaindex/openai"],
            NOT_FETCHED_LLAMA_TS,
        )
    },
    Sdk {
        provider: Some("anthropic"),
        constructors: &[generation("Anthropic", MODEL_KEY)],
        ..sdk(SdkLang::Ecma, &["@llamaindex/anthropic"], NOT_FETCHED_LLAMA_TS)
    },
];

const NOT_FETCHED_LLAMA_PY: Checked = Checked::NotFetched {
    date: CHECKED_ON,
    reason: "the shape follows the integration package convention read from \
             llama-index-llms-openai",
};

const NOT_FETCHED_LLAMA_TS: Checked = Checked::NotFetched {
    date: CHECKED_ON,
    reason: "the repo now holds only a deprecation notice and the npm pages carry no readme; \
             the shape follows the package's last published examples",
};

/// The page that holds `init_chat_model` and LangChain's provider list.
const LANGCHAIN_CHAT_MODELS_BASE: &str =
    "https://github.com/langchain-ai/langchain/blob/master/libs/langchain_v1/langchain/chat_models/base.py";

/// LangChain's provider keys for `init_chat_model` (`_BUILTIN_PROVIDERS`): a `model_provider`
/// keyword or a `key:` model prefix names a provider only when it is one of these. Each maps to
/// the table's provider name, or to `None` when the key is not one of the table's providers (a
/// cloud host, a router or a provider the table does not list): such a key is named in the
/// reason, never turned into a provider.
pub(crate) struct ProviderKeys {
    pub(crate) keys: &'static [(&'static str, Option<&'static str>)],
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) checked: Checked,
}

pub(crate) const LANGCHAIN_PROVIDER_KEYS: ProviderKeys = ProviderKeys {
    keys: &[
        ("anthropic", Some("anthropic")),
        ("anthropic_bedrock", None),
        ("azure_ai", None),
        ("azure_openai", None),
        ("baseten", None),
        ("bedrock", None),
        ("bedrock_converse", None),
        ("bedrock_mantle_anthropic", None),
        ("bedrock_mantle_openai", None),
        ("cohere", None),
        ("deepseek", None),
        ("fireworks", None),
        ("google_anthropic_vertex", None),
        ("google_genai", Some("google")),
        ("google_vertexai", None),
        ("groq", None),
        ("huggingface", None),
        ("ibm", None),
        ("langsmith", None),
        ("litellm", None),
        ("meta", None),
        ("mistralai", Some("mistral")),
        ("nvidia", None),
        ("ollama", None),
        ("openai", Some("openai")),
        ("openrouter", None),
        ("perplexity", None),
        ("together", None),
        ("upstage", None),
        ("xai", None),
    ],
    checked: refetched(LANGCHAIN_CHAT_MODELS_BASE),
};

/// Every SDK row.
#[cfg(test)]
pub fn sdks() -> &'static [Sdk] {
    SDKS
}

/// The SDK rows of one language.
pub fn sdks_for(lang: SdkLang) -> impl Iterator<Item = &'static Sdk> {
    SDKS.iter().filter(move |s| s.lang == lang)
}

/// The client methods of every SDK of `lang` whose path is `path`, with the SDK each belongs
/// to. Used for a call whose client is made in another file: the shape alone names the SDK.
pub fn methods_named(lang: SdkLang, path: &str) -> Vec<(&'static Sdk, &'static Shape)> {
    sdks_for(lang)
        .flat_map(|sdk| sdk.methods.iter().map(move |m| (sdk, m)))
        .filter(|(_, m)| m.name == path)
        .collect()
}

/// Whether `sdk`'s row lists `name` as something other than a function: a client, a
/// constructor, a provider function or a provider factory. A call of such a name is never an
/// unlisted function (#1025). A listed function's name is not counted: from the module itself
/// it is found before this is asked, and from a subpath the table does not match it, so there it
/// is an unlisted function, never dropped (review round 1 of PR 1034).
pub fn lists_name(sdk: &Sdk, name: &str) -> bool {
    sdk.clients.iter().any(|c| c.name == name)
        || sdk.constructors.iter().any(|s| s.name == name)
        || sdk.provider_functions.contains(&name)
        || sdk.provider_factories.contains(&name)
}

/// Words that must appear in a file before it is worth parsing: every module and every method
/// path segment the table names. Keeps the extractor off files that cannot hold a call.
pub fn hints(lang: SdkLang) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for sdk in sdks_for(lang) {
        out.extend(sdk.modules.iter().copied());
        // The last part of a dotted module too: `from google import genai` never spells
        // `google.genai`, and a call of one of its functions the table does not list must still
        // be read (#1025).
        out.extend(
            sdk.modules
                .iter()
                .filter_map(|m| m.rsplit_once('.').map(|(_, last)| last)),
        );
        for shape in sdk.methods {
            // Every segment but the verb (`completions`, `messages`, `models`), or the whole
            // name when it is one word (`getGenerativeModel`). A file whose client is made
            // elsewhere still names its method path, so it is still read.
            let segments: Vec<&'static str> = shape.name.split('.').collect();
            match segments.split_last() {
                Some((last, [])) => out.push(last),
                Some((_, rest)) => out.extend(rest.iter().copied()),
                None => {}
            }
        }
        out.extend(sdk.constructors.iter().map(|s| s.name));
        out.extend(sdk.functions.iter().map(|s| s.name));
    }
    out.sort_unstable();
    out.dedup();
    out
}
