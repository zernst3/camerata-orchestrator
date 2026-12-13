//! Python: a positive case and a negative twin for every SDK in the table.

use super::*;
use crate::ai_app::inventory::Language;

// ── OpenAI ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn openai_client_chat_completion_is_a_call_site() {
    let site = one(
        "app/chat.py",
        r#"from openai import OpenAI

client = OpenAI()


def reply(question):
    return client.chat.completions.create(model="acme-chat-1", messages=[])
"#,
    );
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(operation(&site), Some(Operation::Generation));
    assert_eq!(site.model, literal("acme-chat-1"));
    assert_eq!(site.language, Language::Python);
    assert_eq!(site.location().line, 7);
    assert_eq!(site.location().column, 12);
    assert_eq!(site.location().scope, Scope::function(["reply"]));
}

#[test]
fn openai_module_client_and_async_client_are_call_sites() {
    let found = sites(&[(
        "app/batch.py",
        r#"import openai
from openai import AsyncOpenAI


class Batch:
    def __init__(self):
        self.client = AsyncOpenAI()

    async def embed(self, text):
        return await self.client.embeddings.create(model="acme-embed-1", input=text)


def legacy(text):
    return openai.chat.completions.create(model="acme-chat-0", messages=[])
"#,
    )]);
    let got: Vec<(Vec<String>, Option<Operation>, ModelId)> = found
        .iter()
        .map(|s| {
            let scope = match &s.location().scope {
                Scope::Module => Vec::new(),
                Scope::Function { path } => path.segments().to_vec(),
            };
            (scope, operation(s), s.model.clone())
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                vec!["Batch".to_string(), "embed".to_string()],
                Some(Operation::Embedding),
                literal("acme-embed-1")
            ),
            (
                vec!["legacy".to_string()],
                Some(Operation::Generation),
                literal("acme-chat-0")
            ),
        ]
    );
}

#[test]
fn openai_twin_a_local_module_named_like_the_sdk_is_not_a_call_site() {
    none(
        "app/chat.py",
        r#"from .openai_stub import OpenAI

client = OpenAI()
# client.chat.completions.create(model="acme-chat-1")


def reply(question):
    return client.chat.completions.list(limit=2, note="openai chat.completions.create")
"#,
    );
}

// ── Anthropic ───────────────────────────────────────────────────────────────────────────────

#[test]
fn anthropic_message_is_a_call_site() {
    let site = one(
        "app/summarize.py",
        r#"import anthropic


def summarize(text):
    client = anthropic.Anthropic()
    return client.messages.create(model="acme-sonnet-1", max_tokens=100, messages=[])
"#,
    );
    assert_eq!(site.library, "anthropic");
    assert_eq!(provider(&site), Some("anthropic"));
    assert_eq!(site.model, literal("acme-sonnet-1"));
}

#[test]
fn anthropic_twin_a_messaging_client_without_a_model_is_not_a_call_site() {
    none(
        "app/notify.py",
        r#"from twilio.rest import Client


def notify(to):
    client = Client()
    return client.messages.create(to=to, body="anthropic summary ready")
"#,
    );
}

// ── Google ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn google_genai_generate_content_is_a_call_site() {
    let site = one(
        "app/gemini.py",
        r#"from google import genai

client = genai.Client()


async def ask(q):
    return await client.aio.models.generate_content(model="acme-flash-2", contents=q)
"#,
    );
    assert_eq!(site.library, "google.genai");
    assert_eq!(provider(&site), Some("google"));
    assert_eq!(site.model, literal("acme-flash-2"));
}

#[test]
fn google_genai_twin_another_client_class_is_not_a_call_site() {
    none(
        "app/gemini.py",
        r#"from google.cloud import storage

client = storage.Client()


def ask(q):
    return client.models.generate_content(contents=q)
"#,
    );
}

#[test]
fn google_generativeai_model_and_embedding_are_call_sites() {
    let found = sites(&[(
        "app/old_gemini.py",
        r#"import google.generativeai as genai

model = genai.GenerativeModel("acme-pro-1")
vector = genai.embed_content(model="acme-embed-3", content="hi")
"#,
    )]);
    let got: Vec<(Option<Operation>, ModelId)> = found
        .iter()
        .map(|s| (operation(s), s.model.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (Some(Operation::Generation), literal("acme-pro-1")),
            (Some(Operation::Embedding), literal("acme-embed-3")),
        ]
    );
    assert!(found.iter().all(|s| s.library == "google.generativeai"));
}

#[test]
fn google_generativeai_twin_a_model_class_from_elsewhere_is_not_a_call_site() {
    none(
        "app/old_gemini.py",
        r#"from acme.ml import GenerativeModel

model = GenerativeModel("acme-pro-1")
"#,
    );
}

// ── Mistral ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn mistral_chat_complete_is_a_call_site() {
    let site = one(
        "app/mistral_chat.py",
        r#"from mistralai import Mistral

with Mistral(api_key="x") as mistral:
    res = mistral.chat.complete(model="acme-small-1", messages=[])
"#,
    );
    assert_eq!(site.library, "mistralai");
    assert_eq!(provider(&site), Some("mistral"));
    assert_eq!(site.model, literal("acme-small-1"));
}

#[test]
fn mistral_twin_a_method_outside_the_table_has_no_kind() {
    // Before #998 this had no entry; a `model` keyword on a listed client now fails closed.
    unlisted_only(
        "app/mistral_chat.py",
        r#"from mistralai import Mistral

with Mistral(api_key="x") as mistral:
    res = mistral.files.upload(file="acme.jsonl", model="acme-small-1")
"#,
        1,
    );
}

// ── LangChain ───────────────────────────────────────────────────────────────────────────────

#[test]
fn langchain_chat_models_are_call_sites() {
    let found = sites(&[(
        "app/chain.py",
        r#"from langchain_anthropic import ChatAnthropic
from langchain.chat_models import init_chat_model
import langchain_openai

careful = ChatAnthropic(model_name="acme-opus-1")
fast = langchain_openai.ChatOpenAI(model="acme-mini-1")
any_model = init_chat_model("acme-chat-4", model_provider="openai")
"#,
    )]);
    let got: Vec<(&str, Option<&str>, ModelId)> = found
        .iter()
        .map(|s| (s.library.as_str(), provider(s), s.model.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "langchain_anthropic",
                Some("anthropic"),
                literal("acme-opus-1")
            ),
            ("langchain_openai", Some("openai"), literal("acme-mini-1")),
            (
                "langchain.chat_models",
                Some("openai"),
                literal("acme-chat-4")
            ),
        ]
    );
}

#[test]
fn langchain_twin_a_prompt_template_is_not_a_call_site() {
    none(
        "app/chain.py",
        r#"from langchain_core.prompts import ChatPromptTemplate

prompt = ChatPromptTemplate.from_messages([("system", "You are ChatOpenAI(model='x')")])
"#,
    );
}

// ── LlamaIndex ──────────────────────────────────────────────────────────────────────────────

#[test]
fn llamaindex_llm_is_a_call_site() {
    let site = one(
        "app/index.py",
        r#"from llama_index.llms.openai import OpenAI

llm = OpenAI(model="acme-turbo-1")
"#,
    );
    assert_eq!(site.library, "llama_index.llms.openai");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-turbo-1"));
}

#[test]
fn llamaindex_twin_a_reader_is_not_a_call_site() {
    none(
        "app/index.py",
        r#"from llama_index.core import SimpleDirectoryReader

docs = SimpleDirectoryReader(input_dir="data", model="acme-turbo-1").load_data()
"#,
    );
}
