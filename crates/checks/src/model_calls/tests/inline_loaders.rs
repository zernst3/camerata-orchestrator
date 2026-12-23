//! #1106, from the PR 1034 review: a module loaded inline (`require("ai").f(...)`,
//! `(await import("ai")).f(...)`) is read like a named import of it, so its functions, classes,
//! clients and provider functions are never silently dropped. The HTTP client modules loaded the
//! same way name their library (the PR 1073 review). Every model id is made up (`acme-*`).

use super::*;

/// The two loaders, as the start of a callee.
const LOADERS: [(&str, &str); 2] = [
    ("src/a.js", "require(\"MODULE\")"),
    ("src/b.mjs", "(await import(\"MODULE\"))"),
];

/// `body` with `LOAD(module)` written as each loader form, one file per form.
fn each_form(body: &str) -> Vec<(&'static str, String)> {
    LOADERS
        .iter()
        .map(|(path, loader)| {
            let (open, close) = loader.split_once("MODULE").expect("a module slot");
            let mut out = String::new();
            let mut rest = body;
            while let Some((before, after)) = rest.split_once("LOAD(") {
                let (module, tail) = after.split_once(')').expect("a closed LOAD");
                out.push_str(&format!("{before}{open}{module}{close}"));
                rest = tail;
            }
            out.push_str(rest);
            (
                *path,
                format!("export async function go(x) {{\n  {out}\n}}\n"),
            )
        })
        .collect()
}

#[test]
fn a_listed_function_of_an_inline_loaded_module_is_an_entry() {
    for (path, src) in each_form(
        "return LOAD(ai).generateText({ model: LOAD(@ai-sdk/openai).openai(\"acme-text\"), prompt: x });",
    ) {
        let site = one(path, &src);
        assert_eq!(site.library, "ai", "{path}");
        assert_eq!(site.model, literal("acme-text"), "{path}");
        assert_eq!(provider(&site), Some("openai"), "{path}");
        assert_eq!(operation(&site), Some(Operation::Generation), "{path}");
    }
}

#[test]
fn an_unlisted_function_of_an_inline_loaded_module_is_an_entry() {
    for (path, src) in
        each_form("return LOAD(@google/genai).acmeFuture({ model: \"acme-next\", prompt: x });")
    {
        let site = one(path, &src);
        assert_eq!(site.library, "@google/genai", "{path}");
        assert_eq!(site.model, literal("acme-next"), "{path}");
        assert_eq!(provider(&site), Some("google"), "{path}");
        let reason = site.operation.reason().expect("no kind").as_str();
        assert!(reason.contains("`acmeFuture`"), "{reason}");
    }
}

#[test]
fn a_class_or_client_of_an_inline_loaded_module_is_read_as_a_named_import_is() {
    for (path, src) in each_form(
        "const model = new (LOAD(@langchain/openai).ChatOpenAI)({ model: \"acme-chain\" });",
    ) {
        let site = one(path, &src);
        assert_eq!(site.library, "@langchain/openai", "{path}");
        assert_eq!(site.model, literal("acme-chain"), "{path}");
    }
    for (path, src) in each_form(
        "const c = new (LOAD(openai).OpenAI)();\n  return c.chat.completions.create({ model: \"acme-chat\" });",
    ) {
        let site = one(path, &src);
        assert_eq!(site.library, "openai", "{path}");
        assert_eq!(provider(&site), Some("openai"), "{path}");
    }
}

/// The provider package of a model value the table does not list is named in the reason, as for
/// a named import of it.
#[test]
fn an_unlisted_provider_package_loaded_inline_is_named_in_the_reason() {
    for (path, src) in each_form(
        "return LOAD(ai).generateText({ model: LOAD(@ai-sdk/acme).acme(\"acme-text\"), prompt: x });",
    ) {
        let site = one(path, &src);
        assert_eq!(provider(&site), None, "{path}");
        let reason = site.provider.reason().expect("no provider").as_str();
        assert!(reason.contains("@ai-sdk/acme"), "{reason}");
    }
}

/// The twins: no `model` key, a module the table does not list and a specifier the code
/// computes give no entry.
#[test]
fn an_inline_loader_with_no_model_or_no_listed_module_is_not_an_entry() {
    for body in [
        "return LOAD(ai).acmeFuture({ prompt: x });",
        "return LOAD(ai).generateId();",
        "return LOAD(acme-ai).acmeFuture({ model: \"acme-local\" }, \"generateText\");",
    ] {
        for (path, src) in each_form(body) {
            none(path, &src);
        }
    }
    none(
        "src/c.js",
        "module.exports = (name) => require(name).acmeFuture({ model: \"acme-any\", kind: \"generateText\" });\n",
    );
}

#[test]
fn an_inline_loaded_http_client_names_its_library() {
    let url = "\"https://api.openai.com/v1/chat/completions\"";
    for (call, library) in [
        (
            format!("LOAD(axios).post({url}, {{ model: \"acme-http\" }})"),
            "axios",
        ),
        (
            format!("LOAD(axios).default.post({url}, {{ model: \"acme-http\" }})"),
            "axios",
        ),
        (
            format!("LOAD(node-fetch).default({url}, {{ body: JSON.stringify({{ model: \"acme-http\" }}) }})"),
            "fetch",
        ),
        (
            format!("LOAD(undici).fetch({url}, {{ body: JSON.stringify({{ model: \"acme-http\" }}) }})"),
            "fetch",
        ),
        (
            format!("LOAD(ofetch).ofetch.raw({url}, {{ body: {{ model: \"acme-http\" }} }})"),
            "ofetch",
        ),
    ] {
        for (path, src) in each_form(&format!("return {call};")) {
            let site = one(path, &src);
            assert_eq!(site.library, library, "{src}");
            assert_eq!(site.model, literal("acme-http"), "{src}");
            assert_eq!(provider(&site), Some("openai"), "{src}");
        }
    }
}

/// An SDK client loaded inline with the provider's own host is the SDK table's to read: its
/// construction is not a plain HTTP call, as with a named import.
#[test]
fn an_inline_loaded_sdk_client_given_a_host_is_not_a_plain_http_call() {
    for (path, src) in each_form(
        "const c = new (LOAD(openai).OpenAI)({ baseURL: \"https://api.openai.com/v1\" });\n  return c.chat.completions.create({ model: \"acme-chat\" });",
    ) {
        let site = one(path, &src);
        assert_eq!(site.library, "openai", "{path}");
    }
}

/// The twin: another package loaded inline that is given the host is not a request the reader
/// reads, so the entry names no HTTP library.
#[test]
fn an_inline_loaded_module_that_is_no_http_client_names_no_library() {
    for (path, src) in each_form(
        "return LOAD(acme-http).post(\"https://api.openai.com/v1/chat/completions\", { model: \"acme-http\" });",
    ) {
        let site = one(path, &src);
        assert_eq!(site.library, PLAIN_HTTP, "{path}");
        assert!(matches!(site.model, ModelId::NotDetermined { .. }), "{path}");
    }
}
