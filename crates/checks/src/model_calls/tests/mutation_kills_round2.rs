//! Mutation kills from the round 2 run, which covers every file of the module, `table.rs`
//! included: each table row read by a call of its own, the Python module writes one at a time and
//! the shape rule across the Anthropic packages.

use super::*;
use crate::model_calls::table::{self, SdkLang};

// ── Every row is read by a call ─────────────────────────────────────────────────────────────

/// One call per row (or per name in a row) that no other test reads: the provider each must give.
const ROW_CALLS: &[(&str, &str, &str)] = &[
    (
        "src/a.ts",
        "import { generateText } from 'ai';\nimport { createAnthropic } from '@ai-sdk/anthropic';\nconst acme = createAnthropic({});\ngenerateText({ model: acme('acme-sonnet-1'), prompt: 'hi' });\n",
        "anthropic",
    ),
    (
        "src/a.ts",
        "import { generateText } from 'ai';\nimport { google } from '@ai-sdk/google';\ngenerateText({ model: google('acme-flash-1'), prompt: 'hi' });\n",
        "google",
    ),
    (
        "src/a.ts",
        "import { generateText } from 'ai';\nimport { mistral } from '@ai-sdk/mistral';\ngenerateText({ model: mistral('acme-large-1'), prompt: 'hi' });\n",
        "mistral",
    ),
    (
        "src/a.ts",
        "import { generateText } from 'ai';\nimport { createMistral } from '@ai-sdk/mistral';\nconst acme = createMistral({});\ngenerateText({ model: acme('acme-large-1'), prompt: 'hi' });\n",
        "mistral",
    ),
    (
        "src/a.ts",
        "import { ChatGoogleGenerativeAI } from '@langchain/google-genai';\nnew ChatGoogleGenerativeAI({ model: 'acme-flash-1' });\n",
        "google",
    ),
    (
        "src/a.ts",
        "import { ChatMistralAI } from '@langchain/mistralai';\nnew ChatMistralAI({ model: 'acme-large-1' });\n",
        "mistral",
    ),
    (
        "src/a.ts",
        "import { Anthropic } from '@llamaindex/anthropic';\nnew Anthropic({ model: 'acme-sonnet-1' });\n",
        "anthropic",
    ),
    (
        "app/a.py",
        "from google.generativeai import GenerativeModel\nGenerativeModel(model_name='acme-pro-1')\n",
        "google",
    ),
    (
        "app/a.py",
        "from langchain_google_genai import ChatGoogleGenerativeAI\nChatGoogleGenerativeAI(model='acme-flash-1')\n",
        "google",
    ),
    (
        "app/a.py",
        "from langchain_mistralai import ChatMistralAI\nChatMistralAI(model='acme-large-1')\n",
        "mistral",
    ),
    (
        "app/a.py",
        "from llama_index.embeddings.openai import OpenAIEmbedding\nOpenAIEmbedding(model='acme-embed-1')\n",
        "openai",
    ),
    (
        "app/a.py",
        "from llama_index.llms.anthropic import Anthropic\nAnthropic(model='acme-sonnet-1')\n",
        "anthropic",
    ),
    (
        "app/a.py",
        "from llama_index.llms.google_genai import GoogleGenAI\nGoogleGenAI(model='acme-flash-1')\n",
        "google",
    ),
    (
        "app/a.py",
        "from llama_index.llms.mistralai import MistralAI\nMistralAI(model='acme-large-1')\n",
        "mistral",
    ),
];

#[test]
fn each_row_no_other_test_reads_gives_its_provider() {
    for (path, source, expected) in ROW_CALLS {
        let site = one(path, source);
        assert_eq!(provider(&site), Some(*expected), "{source}");
        assert!(site.model.value().is_some(), "{source}: {site:#?}");
    }
}

/// The rows that cite a second page for names their main page does not show. A row that loses
/// its second page would claim a name no page it cites was read for.
#[test]
fn the_rows_with_a_second_page_are_the_ones_read_from_two_pages() {
    let rows: Vec<(SdkLang, &str, usize)> = table::sdks()
        .iter()
        .filter(|sdk| !sdk.also.is_empty())
        .map(|sdk| (sdk.lang, sdk.modules[0], sdk.also.len()))
        .collect();
    assert_eq!(
        rows,
        vec![
            // OpenAI's main page read again for the image, audio and moderation methods (#836),
            // and its videos source for the one video method that takes a model (#998).
            (SdkLang::Ecma, "openai", 3),
            (SdkLang::Python, "openai", 1),
            // The Bedrock row's second page is its Mantle client's source.
            (SdkLang::Ecma, "@anthropic-ai/bedrock-sdk", 2),
            (SdkLang::Ecma, "@anthropic-ai/vertex-sdk", 1),
            // The three clients that extend `Anthropic` also cite the main SDK's changelog for
            // the legacy `completions` they keep (#872).
            (SdkLang::Ecma, "@anthropic-ai/aws-sdk", 2),
            (SdkLang::Ecma, "@anthropic-ai/foundry-sdk", 2),
            (SdkLang::Ecma, "@anthropic-ai/google-cloud-sdk", 2),
            (SdkLang::Python, "anthropic", 1),
            // The image, audio and moderation methods each read from the SDK's own page (#836).
            (SdkLang::Ecma, "@google/genai", 1),
            (SdkLang::Python, "google.genai", 1),
            // The OCR page of each Mistral SDK, the Python source for its `_async` twin, and
            // the Vercel AI SDK's video directory (#998).
            (SdkLang::Ecma, "@mistralai/mistralai", 4),
            (SdkLang::Python, "mistralai", 6),
            (SdkLang::Ecma, "ai", 4),
            // The `@ai-sdk/rsc` row's second page is `streamUI`'s own source, which shows its
            // `model` key (#1069).
            (SdkLang::Ecma, "@ai-sdk/rsc", 1),
        ]
    );
}

// ── The shape rule across the Anthropic packages ────────────────────────────────────────────

#[test]
fn a_client_made_elsewhere_names_every_anthropic_package_whose_client_has_the_method() {
    let site = one(
        "src/p.ts",
        "import { shared } from './clients';\nshared.messages.create({ model: 'acme-sonnet-1', max_tokens: 5, messages: [] });\n",
    );
    assert_eq!(
        site.library,
        "@anthropic-ai/aws-sdk or @anthropic-ai/bedrock-sdk or @anthropic-ai/foundry-sdk or @anthropic-ai/google-cloud-sdk or @anthropic-ai/sdk or @anthropic-ai/vertex-sdk"
    );
    assert!(site.provider.reason().is_some(), "{site:#?}");
}

// ── Python module writes, one at a time ─────────────────────────────────────────────────────

/// A file with a constant dict and a constant class, `body` after them, and a call reading each.
fn python_member_sites(body: &str) -> Vec<CallSite> {
    let source = format!(
        "from openai import OpenAI\nSETTINGS = {{'chat_model': 'acme-1'}}\n\n\nclass Config:\n    MODEL = 'acme-2'\n\n\n{body}\nc = OpenAI()\nc.chat.completions.create(model=SETTINGS['chat_model'], messages=[])\nc.chat.completions.create(model=Config.MODEL, messages=[])\n"
    );
    let found = sites(&[("app/a.py", &source)]);
    assert_eq!(found.len(), 2, "{body}");
    found
}

#[test]
fn each_python_member_write_alone_unsettles_the_value() {
    for (body, written) in [
        ("del SETTINGS['chat_model']", 0),
        ("SETTINGS.update(chat_model=load())", 0),
        ("SETTINGS.setdefault('chat_model', load())", 0),
        ("setattr(Config, 'MODEL', load())", 1),
        ("delattr(Config, 'MODEL')", 1),
    ] {
        let found = python_member_sites(body);
        assert!(
            model_reason(&found[written]).contains("more than once"),
            "{body}: {found:#?}"
        );
        assert!(found[1 - written].model.value().is_some(), "{body}");
    }
}

#[test]
fn twin_python_reads_and_other_calls_are_not_member_writes() {
    for body in [
        "getattr(Config, 'MODEL')",
        "SETTINGS.get('chat_model')",
        "print(SETTINGS, Config)",
    ] {
        let found = python_member_sites(body);
        assert_eq!(found[0].model.value(), Some("acme-1"), "{body}");
        assert_eq!(found[1].model.value(), Some("acme-2"), "{body}");
    }
}

/// The reason for `model=MODEL` after `body`.
#[track_caller]
fn python_name(body: &str) -> CallSite {
    let source = format!(
        "from openai import OpenAI\n{body}\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n"
    );
    one("app/a.py", &source)
}

#[test]
fn an_aliased_import_alone_is_one_import_not_a_second_write() {
    let site = python_name("from acme_models import chat as MODEL");
    let reason = model_reason(&site);
    assert!(reason.contains("imported from"), "{reason}");
}

#[test]
fn twin_a_walrus_inside_a_lambda_binds_the_lambda_name() {
    let site = python_name("MODEL = 'acme-a'\npick = lambda: (MODEL := 'acme-b')");
    assert_eq!(site.model.value(), Some("acme-a"), "{site:#?}");
}

#[test]
fn twin_a_global_in_a_nested_function_does_not_make_the_outer_local_global() {
    let site = python_name(
        "MODEL = 'acme-a'\n\n\ndef outer():\n    MODEL = 'acme-b'\n\n    def inner():\n        global MODEL\n        return MODEL\n\n    return inner\n",
    );
    assert_eq!(site.model.value(), Some("acme-a"), "{site:#?}");
}
