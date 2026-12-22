//! The one table of where a call carries a prompt or data, and the size and template tables.
//!
//! The keys are the SDKs' own argument names (the same SDK pages as the model-call table,
//! `model_calls/table.rs`), in both spellings where the languages differ. A key not listed here
//! is not read as a prompt; a call whose options the reader cannot see whole (a spread, options
//! from outside the function) says so rather than reporting the prompts it saw as all of them.

use crate::ai_app::inventory::{PromptRole, PromptSize};

/// The instruction position: system, developer or instructions text.
pub(crate) const INSTRUCTION_KEYS: &[&str] = &[
    "system",
    "instructions",
    "systemInstruction",
    "system_instruction",
    "systemPrompt",
    "system_prompt",
    "preamble",
];

/// The package of the Vercel AI SDK, whose embedding and speech functions take their text under
/// keys of their own.
pub(crate) const AI_SDK_MODULE: &str = "ai";

/// Keys that carry the text sent when the called function comes from [`AI_SDK_MODULE`]:
/// `embed({ value })`, `embedMany({ values })`, `generateSpeech({ text })`. Read only there,
/// since other SDKs use `text` for output settings (the OpenAI Responses API's `text.format`).
pub(crate) const AI_SDK_TEXT_KEYS: &[&str] = &["value", "values", "text"];

/// The message position: the message list or the plain prompt.
pub(crate) const MESSAGE_KEYS: &[&str] = &["messages", "prompt", "input", "contents", "content"];

/// Option objects nested one level that hold an instruction (Google Gen AI's `config`).
pub(crate) const NESTED_OPTION_KEYS: &[&str] = &["config", "generationConfig", "generation_config"];

/// Positions that carry data but no prompt text (a file to transcribe, a document to read):
/// read for the inputs (#461), never listed as a prompt.
pub(crate) const DATA_KEYS: &[&str] =
    &["file", "document", "documents", "image", "images", "audio"];

/// Call shapes that take their prompt as a plain first argument (`model.generate_content(q)`,
/// `chain.invoke(q)`, `embeddings.embed_query(q)`), by the last segment of the callee. Any
/// other call's plain arguments are a model id, request options or data this extractor does not
/// read, never a prompt (#459 round 1).
pub(crate) const POSITIONAL_PROMPT_METHODS: &[&str] = &[
    "generate_content",
    "generate_content_async",
    "generateContent",
    "generateContentStream",
    "count_tokens",
    "countTokens",
    "send_message",
    "send_message_async",
    "sendMessage",
    "sendMessageStream",
    "invoke",
    "ainvoke",
    "stream",
    "astream",
    "predict",
    "embed_query",
    "aembed_query",
    "embed_documents",
    "aembed_documents",
    "embedQuery",
    "embedDocuments",
];

/// Message roles that put a message in the instruction position.
pub(crate) const INSTRUCTION_ROLES: &[&str] = &["system", "developer"];

/// Keys of a message object that carry no text.
pub(crate) const NON_TEXT_MESSAGE_KEYS: &[&str] = &[
    "role",
    "type",
    "name",
    "id",
    "tool_call_id",
    "toolCallId",
    "cache_control",
    "cacheControl",
];

/// The role of a key at the top of a call's options, or `None` when it is not a prompt key.
pub(crate) fn role_of_key(key: &str) -> Option<PromptRole> {
    if INSTRUCTION_KEYS.contains(&key) {
        Some(PromptRole::Instruction)
    } else if MESSAGE_KEYS.contains(&key) {
        Some(PromptRole::Messages)
    } else {
        None
    }
}

/// The size classes by character count: a prompt shorter than the bound is in the class. One
/// table, so the thresholds are set in one place (#459).
pub const SIZE_CLASSES: &[(PromptSize, usize)] = &[
    (PromptSize::Short, 400),
    (PromptSize::Medium, 4_000),
    (PromptSize::Long, usize::MAX),
];

/// The size class of a prompt of `chars` characters.
pub fn size_class(chars: usize) -> PromptSize {
    SIZE_CLASSES
        .iter()
        .find(|(_, bound)| chars < *bound)
        .map(|(class, _)| *class)
        .unwrap_or(PromptSize::Long)
}

/// The file types a prompt template is recognized by (#459).
pub(crate) const TEMPLATE_EXTENSIONS: &[&str] = &[".txt", ".md", ".jinja", ".prompt"];

/// Whether a path names a template file type.
pub(crate) fn is_template_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    TEMPLATE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}
