//! #1065, from the PR 1034 review: a class the table does not list, imported from a listed
//! SDK module and constructed with a model, is never silently dropped. It is an entry with the
//! operation not determined and the provider not determined, as an unlisted class used as a
//! client is (#872). JavaScript `new` and a call without `new` behave the same. An unlisted
//! class reads `model` plus every key its row's listed constructors read, so LangChain rows read
//! `modelName` and `model_name` too. A construction with no model key gives no entry. Every
//! model id is made up (`acme-*`).

use super::*;

#[track_caller]
fn operation_reason(site: &CallSite) -> String {
    match site.operation.reason() {
        Some(reason) => reason.as_str().to_string(),
        None => panic!(
            "expected a not-determined operation, got {:?}",
            site.operation
        ),
    }
}

#[track_caller]
fn provider_reason(site: &CallSite) -> String {
    match site.provider.reason() {
        Some(reason) => reason.as_str().to_string(),
        None => panic!(
            "expected a not-determined provider, got {:?}",
            site.provider
        ),
    }
}

#[track_caller]
fn unlisted_constructor(
    path: &str,
    source: &str,
    class: &str,
    module: &str,
    model: &str,
) -> CallSite {
    let site = one(path, source);
    assert_eq!(site.library, module);
    assert_eq!(site.model, literal(model));
    assert!(site.operation.value().is_none(), "{site:#?}");
    let reason = operation_reason(&site);
    assert!(reason.contains(&format!("`{class}`")), "{reason}");
    assert!(reason.contains(&format!("`{module}`")), "{reason}");
    assert!(
        reason.contains("is not in the table of SDK constructors"),
        "{reason}"
    );
    assert!(reason.contains("not determined"), "{reason}");
    let provider = provider_reason(&site);
    assert!(provider.contains(&format!("`{class}`")), "{provider}");
    assert!(provider.contains("not determined"), "{provider}");
    site
}

/// Item 1: an unlisted class from a listed SDK module, constructed with a model, is an entry
/// with the operation not determined in both languages, for LangChain and LlamaIndex rows.
#[test]
fn item1_an_unlisted_class_constructed_with_a_model_is_an_entry_in_both_languages() {
    let js = "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = new ChatAcmeNext({ model: \"acme-js\" });\n";
    unlisted_constructor(
        "src/llm.ts",
        js,
        "ChatAcmeNext",
        "@langchain/openai",
        "acme-js",
    );

    let py = "from langchain_openai import ChatAcmeNext\n\
llm = ChatAcmeNext(model=\"acme-py\")\n";
    unlisted_constructor(
        "app/llm.py",
        py,
        "ChatAcmeNext",
        "langchain_openai",
        "acme-py",
    );

    let llama_js = "import { ChatAcmeNext } from \"@llamaindex/openai\";\n\
export const llm = new ChatAcmeNext({ model: \"acme-llama-js\" });\n";
    unlisted_constructor(
        "src/llama.ts",
        llama_js,
        "ChatAcmeNext",
        "@llamaindex/openai",
        "acme-llama-js",
    );

    let llama_py = "from llama_index.llms.openai import ChatAcmeNext\n\
llm = ChatAcmeNext(model=\"acme-llama-py\")\n";
    unlisted_constructor(
        "app/llama.py",
        llama_py,
        "ChatAcmeNext",
        "llama_index.llms.openai",
        "acme-llama-py",
    );

    let document = "import { Document } from \"llamaindex\";\n\
export const doc = new Document({ text: \"new OpenAI({ model })\", model: \"acme-document\" });\n";
    unlisted_constructor(
        "src/document.ts",
        document,
        "Document",
        "llamaindex",
        "acme-document",
    );

    let scope = "import { AnthropicNextCloud } from \"@anthropic-ai/next-cloud-sdk\";\n\
export const client = new AnthropicNextCloud({ model: \"acme-scope\" });\n";
    unlisted_constructor(
        "src/scope.ts",
        scope,
        "AnthropicNextCloud",
        "@anthropic-ai/next-cloud-sdk",
        "acme-scope",
    );
}

/// Item 2: JavaScript `new` and a call without `new` behave the same for an unlisted class.
#[test]
fn item2_javascript_new_and_a_call_without_new_behave_the_same() {
    let with_new = one(
        "src/new.ts",
        "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = new ChatAcmeNext({ model: \"acme-new\" });\n",
    );
    let without_new = one(
        "src/call.ts",
        "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = ChatAcmeNext({ model: \"acme-new\" });\n",
    );
    assert_eq!(with_new.library, without_new.library);
    assert_eq!(with_new.provider, without_new.provider);
    assert_eq!(with_new.operation, without_new.operation);
    assert_eq!(with_new.model, without_new.model);
    assert!(with_new.operation.value().is_none(), "{with_new:#?}");
    assert_eq!(with_new.model, literal("acme-new"));

    let new_twin = "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = new ChatAcmeNext({ temperature: 0 });\n";
    none("src/new_twin.ts", new_twin);
    let call_twin = "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = ChatAcmeNext({ temperature: 0 });\n";
    none("src/call_twin.ts", call_twin);
}

/// Item 3: the Python construction entry sits beside the #872 storing of the class. A wrapper
/// stored with a model is a construction entry, and a client class with no model is still
/// stored for the method call that names the model.
#[test]
fn item3_python_construction_entry_sits_beside_the_872_storing_of_the_class() {
    let stored = "from langchain_openai import ChatAcmeNext\n\
llm = ChatAcmeNext(model=\"acme-wrapper\")\n\
llm.invoke(\"hello\")\n";
    unlisted_constructor(
        "app/wrapper.py",
        stored,
        "ChatAcmeNext",
        "langchain_openai",
        "acme-wrapper",
    );

    let both = "from langchain_openai import ChatAcmeNext\n\
llm = ChatAcmeNext(model=\"acme-wrapper\")\n\
llm.invoke(model=\"acme-call\")\n";
    let found = sites(&[("app/both.py", both)]);
    assert_eq!(found.len(), 2, "{found:#?}");

    let client = "from anthropic import AnthropicNextCloud\n\
client = AnthropicNextCloud()\n\
client.messages.create(model=\"acme-sonnet-1\", max_tokens=5, messages=[])\n";
    let site = one("app/client.py", client);
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert_eq!(provider(&site), None);
    assert!(provider_reason(&site).contains("AnthropicNextCloud"));
}

/// Item 4: LangChain rows read `modelName` and `model_name` for unlisted classes, as their
/// listed constructors do, with `new` and without `new` in JavaScript.
#[test]
fn item4_langchain_rows_read_model_name_keys_for_unlisted_classes() {
    let js = "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = new ChatAcmeNext({ modelName: \"acme-js\" });\n";
    unlisted_constructor(
        "src/name.ts",
        js,
        "ChatAcmeNext",
        "@langchain/openai",
        "acme-js",
    );

    let js_call = "import { ChatAcmeNext } from \"@langchain/anthropic\";\n\
export const llm = ChatAcmeNext({ modelName: \"acme-js-call\" });\n";
    unlisted_constructor(
        "src/name_call.ts",
        js_call,
        "ChatAcmeNext",
        "@langchain/anthropic",
        "acme-js-call",
    );

    let py = "from langchain_openai import ChatAcmeNext\n\
llm = ChatAcmeNext(model_name=\"acme-py\")\n";
    unlisted_constructor(
        "app/name.py",
        py,
        "ChatAcmeNext",
        "langchain_openai",
        "acme-py",
    );
}

/// Item 5: a construction with no model key, or a class from a module no row lists, gives no
/// entry in either language.
#[test]
fn item5_an_unlisted_class_without_a_model_is_not_an_entry_in_either_language() {
    let js = "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = new ChatAcmeNext({ temperature: 0 });\n";
    none("src/llm.ts", js);

    let js_call = "import { ChatAcmeNext } from \"@langchain/openai\";\n\
export const llm = ChatAcmeNext({ temperature: 0 });\n";
    none("src/llm_call.ts", js_call);

    let py = "from langchain_openai import ChatAcmeNext\n\
llm = ChatAcmeNext(temperature=0)\n";
    none("app/llm.py", py);

    let other_js = "import { ChatAcmeNext } from \"@acme/chat\";\n\
export const llm = new ChatAcmeNext({ model: \"acme-not-listed\" });\n";
    none("src/other.ts", other_js);

    let other_py = "from acme_chat import ChatAcmeNext\n\
llm = ChatAcmeNext(model=\"acme-not-listed\")\n";
    none("app/other.py", other_py);
}

/// Review round 2: every unlisted class reads `model` as well as the keys its row's listed
/// constructors read. On the `google.generativeai` row the listed constructor reads
/// `model_name`, so an unlisted class constructed with `model` is still an entry.
#[test]
fn review_round2_unlisted_class_reads_model_on_the_google_generativeai_row() {
    let with_model = "from google.generativeai import AcmeModel\n\
model = AcmeModel(model=\"acme-gemini-model\")\n";
    unlisted_constructor(
        "app/gemini.py",
        with_model,
        "AcmeModel",
        "google.generativeai",
        "acme-gemini-model",
    );

    let with_model_name = "from google.generativeai import AcmeModel\n\
model = AcmeModel(model_name=\"acme-gemini-name\")\n";
    unlisted_constructor(
        "app/gemini_name.py",
        with_model_name,
        "AcmeModel",
        "google.generativeai",
        "acme-gemini-name",
    );

    let twin = "from google.generativeai import AcmeModel\n\
model = AcmeModel(temperature=0)\n";
    none("app/gemini_twin.py", twin);
}

/// Review round 2: an unlisted class called through a plain dotted Python import
/// (`import google.genai`) is an entry, as the same form of an unlisted function is.
#[test]
fn review_round2_unlisted_class_through_a_plain_dotted_import_is_an_entry() {
    let src = "import google.genai\n\
model = google.genai.AcmeFuture(model=\"acme-dotted\")\n";
    unlisted_constructor(
        "app/dotted.py",
        src,
        "AcmeFuture",
        "google.genai",
        "acme-dotted",
    );

    let twin = "import google.genai\n\
model = google.genai.AcmeFuture(temperature=0)\n";
    none("app/dotted_twin.py", twin);
}

/// Review round 2: an unlisted class constructed through a JavaScript namespace import is an
/// entry.
#[test]
fn review_round2_unlisted_class_through_a_javascript_namespace_is_an_entry() {
    let src = "import * as genai from \"@google/genai\";\n\
export const model = new genai.AcmeFuture({ model: \"acme-namespace\" });\n";
    unlisted_constructor(
        "src/namespace.ts",
        src,
        "AcmeFuture",
        "@google/genai",
        "acme-namespace",
    );

    let twin = "import * as genai from \"@google/genai\";\n\
export const model = new genai.AcmeFuture({ temperature: 0 });\n";
    none("src/namespace_twin.ts", twin);
}

/// Review round 2: an unlisted class constructed through a JavaScript `require` is an entry.
#[test]
fn review_round2_unlisted_class_through_a_javascript_require_is_an_entry() {
    let src = "const { ChatAcmeNext } = require(\"@langchain/openai\");\n\
module.exports = () => new ChatAcmeNext({ model: \"acme-required\" });\n";
    unlisted_constructor(
        "src/require.js",
        src,
        "ChatAcmeNext",
        "@langchain/openai",
        "acme-required",
    );

    let twin = "const { ChatAcmeNext } = require(\"@langchain/openai\");\n\
module.exports = () => new ChatAcmeNext({ temperature: 0 });\n";
    none("src/require_twin.js", twin);
}

/// Review round 2: the keys an unlisted class reads are `model` plus the union of every listed
/// constructor key, each once.
#[test]
fn review_round2_unlisted_class_keys_are_model_plus_the_union_of_constructor_keys() {
    use crate::model_calls::table::{self, SdkLang};

    let google = table::sdks_for(SdkLang::Python)
        .find(|sdk| sdk.modules.contains(&"google.generativeai"))
        .expect("google.generativeai row");
    assert_eq!(
        table::unlisted_class_model_keys(google),
        vec!["model", "model_name"]
    );

    let langchain = table::sdks_for(SdkLang::Ecma)
        .find(|sdk| sdk.modules.contains(&"@langchain/openai"))
        .expect("@langchain/openai row");
    assert_eq!(
        table::unlisted_class_model_keys(langchain),
        vec!["model", "modelName"]
    );
}
