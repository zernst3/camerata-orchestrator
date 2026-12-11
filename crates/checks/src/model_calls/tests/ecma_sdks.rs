//! JavaScript and TypeScript: a positive case and a negative twin for every SDK in the table.
//! Each twin keeps the positive's words and changes the one thing that makes it a model call.

use super::*;
use crate::ai_app::inventory::Language;

// ── OpenAI ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn openai_chat_completion_is_a_call_site() {
    let site = one(
        "src/chat.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export async function reply(question: string) {
  return client.chat.completions.create({ model: "acme-chat-1", messages: [] });
}
"#,
    );
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(operation(&site), Some(Operation::Generation));
    assert_eq!(site.model, literal("acme-chat-1"));
    assert_eq!(site.language, Language::TypeScript);
    assert_eq!(site.location().line, 4);
    assert_eq!(site.location().column, 10);
    assert_eq!(site.location().scope, Scope::function(["reply"]));
}

#[test]
fn openai_twin_a_client_of_another_library_is_not_a_call_site() {
    none(
        "src/chat.ts",
        r#"import OpenAI from "./local-openai-mock";
const client = new OpenAI();
// client.chat.completions.create({ model: "acme-chat-1" }) from "openai"
export async function reply(question: string) {
  return client.chat.completions.create({ model: "acme-chat-1", messages: [] });
}
"#,
    );
}

#[test]
fn openai_responses_and_embeddings_carry_their_operation() {
    let found = sites(&[(
        "src/ai.js",
        r#"const { OpenAI } = require("openai");
const openai = new OpenAI();
async function run() {
  await openai.responses.create({ model: "acme-r-1", input: "hi" });
  await openai.embeddings.create({ model: "acme-embed-1", input: "hi" });
}
"#,
    )]);
    let got: Vec<(Option<Operation>, ModelId)> = found
        .iter()
        .map(|s| (operation(s), s.model.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (Some(Operation::Generation), literal("acme-r-1")),
            (Some(Operation::Embedding), literal("acme-embed-1")),
        ]
    );
    assert!(found.iter().all(|s| s.language == Language::JavaScript));
}

// ── Anthropic ───────────────────────────────────────────────────────────────────────────────

#[test]
fn anthropic_message_is_a_call_site() {
    let site = one(
        "server/summarize.ts",
        r#"import Anthropic from "@anthropic-ai/sdk";
export class Summarizer {
  private client = new Anthropic();
  async summarize(text: string) {
    return this.client.messages.create({ model: "acme-sonnet-1", max_tokens: 100, messages: [] });
  }
}
"#,
    );
    assert_eq!(site.library, "@anthropic-ai/sdk");
    assert_eq!(provider(&site), Some("anthropic"));
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert_eq!(
        site.location().scope,
        Scope::function(["Summarizer", "summarize"])
    );
}

#[test]
fn anthropic_twin_a_messaging_client_without_a_model_is_not_a_call_site() {
    none(
        "server/notify.ts",
        r#"import Twilio from "twilio";
export class Notifier {
  private client = new Twilio();
  async send(to: string) {
    return this.client.messages.create({ to, body: "your anthropic summary is ready" });
  }
}
"#,
    );
}

// ── Vercel AI SDK ───────────────────────────────────────────────────────────────────────────

#[test]
fn vercel_generate_text_takes_provider_and_model_from_the_provider_function() {
    let found = sites(&[(
        "app/api/chat/route.ts",
        r#"import { generateText, embed } from "ai";
import { anthropic } from "@ai-sdk/anthropic";
import { openai } from "@ai-sdk/openai";
export async function POST(req: Request) {
  const a = await generateText({ model: anthropic("acme-haiku-1"), prompt: "hi" });
  const b = await embed({ model: openai.embedding("acme-embed-2"), value: "hi" });
  return Response.json({ a, b });
}
"#,
    )]);
    let got: Vec<(&str, Option<&str>, Option<Operation>, ModelId)> = found
        .iter()
        .map(|s| {
            (
                s.library.as_str(),
                provider(s),
                operation(s),
                s.model.clone(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "ai",
                Some("anthropic"),
                Some(Operation::Generation),
                literal("acme-haiku-1")
            ),
            (
                "ai",
                Some("openai"),
                Some(Operation::Embedding),
                literal("acme-embed-2")
            ),
        ]
    );
}

#[test]
fn vercel_twin_a_local_generate_text_is_not_a_call_site() {
    none(
        "app/api/chat/route.ts",
        r#"import { generateText } from "./text-helpers";
import { openai } from "@ai-sdk/openai";
export async function POST(req: Request) {
  return generateText({ model: "plain", prompt: "generateText from ai" });
}
"#,
    );
}

// ── Google ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn google_genai_generate_content_is_a_call_site() {
    let site = one(
        "src/gemini.mjs",
        r#"import { GoogleGenAI } from "@google/genai";
const ai = new GoogleGenAI({});
export const ask = async (q) => ai.models.generateContent({ model: "acme-flash-2", contents: q });
"#,
    );
    assert_eq!(site.library, "@google/genai");
    assert_eq!(provider(&site), Some("google"));
    assert_eq!(site.model, literal("acme-flash-2"));
    assert_eq!(site.location().scope, Scope::function(["ask"]));
}

#[test]
fn google_genai_twin_the_name_in_a_string_and_a_comment_is_not_a_call_site() {
    none(
        "src/gemini.mjs",
        r#"// import { GoogleGenAI } from "@google/genai";
// const ai = new GoogleGenAI({});
export const ask = (q) => `ai.models.generateContent({ model: "acme-flash-2", contents: ${q} })`;
"#,
    );
}

#[test]
fn google_generative_ai_model_object_is_a_call_site_with_operation_not_determined() {
    let site = one(
        "src/old-gemini.js",
        r#"const { GoogleGenerativeAI } = require("@google/generative-ai");
const genAI = new GoogleGenerativeAI(process.env.ACME_KEY);
const model = genAI.getGenerativeModel({ model: "acme-pro-1" });
"#,
    );
    assert_eq!(site.library, "@google/generative-ai");
    assert_eq!(provider(&site), Some("google"));
    assert_eq!(site.model, literal("acme-pro-1"));
    assert!(site.operation.reason().is_some(), "{:?}", site.operation);
    assert_eq!(site.location().scope, Scope::Module);
}

#[test]
fn google_generative_ai_twin_another_get_generative_model_is_not_a_call_site() {
    none(
        "src/old-gemini.js",
        r#"const { GoogleGenerativeAI } = require("./fake-generative-ai");
const genAI = new GoogleGenerativeAI(process.env.ACME_KEY);
const model = genAI.getGenerativeModel({ model: "acme-pro-1" });
"#,
    );
}

// ── Mistral ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn mistral_chat_complete_is_a_call_site() {
    let site = one(
        "src/mistral.ts",
        r#"import { Mistral } from "@mistralai/mistralai";
const mistral = new Mistral({ apiKey: process.env.ACME_KEY });
export const run = () => mistral.chat.complete({ model: "acme-small-1", messages: [] });
"#,
    );
    assert_eq!(site.library, "@mistralai/mistralai");
    assert_eq!(provider(&site), Some("mistral"));
    assert_eq!(site.model, literal("acme-small-1"));
}

#[test]
fn mistral_twin_a_method_outside_the_table_has_no_kind() {
    // Before #998 this had no entry; a `model` key on a listed client now fails closed.
    unlisted_only(
        "src/mistral.ts",
        r#"import { Mistral } from "@mistralai/mistralai";
const mistral = new Mistral({ apiKey: process.env.ACME_KEY });
export const run = () => mistral.files.upload({ file: "acme.jsonl", model: "acme-small-1" });
"#,
        1,
    );
}

// ── LangChain ───────────────────────────────────────────────────────────────────────────────

#[test]
fn langchain_chat_model_constructor_is_a_call_site() {
    let found = sites(&[(
        "src/chain.ts",
        r#"import { ChatOpenAI, OpenAIEmbeddings } from "@langchain/openai";
import { ChatAnthropic } from "@langchain/anthropic";
const fast = new ChatOpenAI({ model: "acme-mini-1", temperature: 0 });
const careful = new ChatAnthropic({ modelName: "acme-opus-1" });
const vectors = new OpenAIEmbeddings();
"#,
    )]);
    let got: Vec<(&str, Option<&str>, Option<Operation>)> = found
        .iter()
        .map(|s| (s.library.as_str(), provider(s), operation(s)))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "@langchain/openai",
                Some("openai"),
                Some(Operation::Generation)
            ),
            (
                "@langchain/anthropic",
                Some("anthropic"),
                Some(Operation::Generation)
            ),
            (
                "@langchain/openai",
                Some("openai"),
                Some(Operation::Embedding)
            ),
        ]
    );
    assert_eq!(found[0].model, literal("acme-mini-1"));
    assert_eq!(found[1].model, literal("acme-opus-1"));
    assert!(model_reason(&found[2]).contains("names no model"));
}

#[test]
fn langchain_twin_a_class_of_the_same_name_from_elsewhere_is_not_a_call_site() {
    none(
        "src/chain.ts",
        r#"import { ChatOpenAI } from "./my-chat";
const fast = new ChatOpenAI({ model: "acme-mini-1" });
"#,
    );
}

// ── LlamaIndex ──────────────────────────────────────────────────────────────────────────────

#[test]
fn llamaindex_llm_constructor_is_a_call_site() {
    let site = one(
        "src/index.ts",
        r#"import { OpenAI } from "llamaindex";
export const llm = new OpenAI({ model: "acme-turbo-1" });
"#,
    );
    assert_eq!(site.library, "llamaindex");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-turbo-1"));
}

#[test]
fn llamaindex_twin_a_document_class_is_not_a_call_site() {
    none(
        "src/index.ts",
        r#"import { Document } from "llamaindex";
export const doc = new Document({ text: "new OpenAI({ model })", model: "acme-turbo-1" });
"#,
    );
}
