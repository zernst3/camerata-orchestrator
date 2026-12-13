//! Names only: an endpoint URL or an API key in the client options never reaches the output.

use super::*;

/// Made-up values; each must never appear in the map's JSON.
const KEY: &str = "pcsk_acme7f3k9q2x8v1m4n6b0c5z";
const URL: &str = "https://acme-docs-7f3k.svc.acme-region.pinecone.example";
const HOST: &str = "acme-docs-7f3k.svc.acme-region";

#[track_caller]
fn never_in_output(files: &[(&str, &str)]) {
    let inv = inventory(files);
    let json = inv.map.to_json().unwrap();
    for secret in [KEY, URL, HOST] {
        assert!(
            !json.contains(secret),
            "{secret} reached the output: {json}"
        );
    }
    let unread = format!("{:?}", inv.unread);
    for secret in [KEY, URL, HOST] {
        assert!(!unread.contains(secret), "{secret} reached the unread list");
    }
}

#[test]
fn a_key_and_an_endpoint_in_the_client_options_never_reach_the_output_ts() {
    let source = format!(
        r#"import {{ Pinecone }} from "@pinecone-database/pinecone";
const pc = new Pinecone({{ apiKey: "{KEY}", controllerHostUrl: "{URL}" }});
const index = pc.index("acme-docs", "{URL}");
export const search = (vector: number[]) => index.query({{ vector, topK: 3 }});
"#
    );
    never_in_output(&[("src/search.ts", &source)]);
    let store = one_store("src/search.ts", &source);
    assert_eq!(name(&store), Some("acme-docs"));
}

#[test]
fn a_key_and_an_endpoint_in_the_client_options_never_reach_the_output_js() {
    let source = format!(
        r#"import {{ QdrantClient }} from "@qdrant/js-client-rest";
const client = new QdrantClient({{ url: "{URL}", apiKey: "{KEY}" }});
export const search = (vector) => client.search("acme-products", {{ vector }});
"#
    );
    never_in_output(&[("src/search.js", &source)]);
}

#[test]
fn a_key_and_an_endpoint_in_the_client_options_never_reach_the_output_py() {
    let source = format!(
        r#"from pinecone import Pinecone

pc = Pinecone(api_key="{KEY}")
index = pc.Index(host="{URL}")
index.query(vector=[0.1], top_k=3)
"#
    );
    never_in_output(&[("app/search.py", &source)]);
    let store = one_store("app/search.py", &source);
    assert!(store.name.reason().is_some(), "{:?}", store.name);
}

#[test]
fn a_key_passed_where_a_name_goes_is_never_copied_py() {
    let source = format!(
        r#"import chromadb

client = chromadb.HttpClient()
col = client.get_collection("{KEY}")
col.query(query_texts=["x"])
"#
    );
    never_in_output(&[("app/search.py", &source)]);
    let store = one_store("app/search.py", &source);
    not_determined(&store.name, "key");
}

#[test]
fn an_address_passed_where_a_name_goes_is_never_copied_ts() {
    let source = format!(
        r#"import {{ ChromaClient }} from "chromadb";
const client = new ChromaClient();
export const get = () => client.getCollection({{ name: "{URL}" }}).then((c) => c.query({{}}));
"#
    );
    never_in_output(&[("src/search.ts", &source)]);
}

#[test]
fn an_mcp_server_url_never_reaches_the_output_py() {
    let source = format!(
        r#"import anthropic

client = anthropic.Anthropic(api_key="{KEY}")
reply = client.beta.messages.create(
    model="acme-opus-1",
    max_tokens=10,
    messages=[],
    mcp_servers=[{{"type": "url", "url": "{URL}", "name": "acme-tickets", "authorization_token": "{KEY}"}}],
)
"#
    );
    never_in_output(&[("app/agent.py", &source)]);
    let site = one("app/agent.py", &source);
    complete_tools(&site, &["acme-tickets"]);
}

#[test]
fn twin_a_plain_name_is_copied_py() {
    let store = one_store(
        "app/search.py",
        r#"import chromadb

client = chromadb.HttpClient()
col = client.get_collection("acme-faq")
col.query(query_texts=["x"])
"#,
    );
    assert_eq!(name(&store), Some("acme-faq"));
}

// ── Reasons never quote code (#460 review, round 1, must-fix 1) ─────────────────────────────

/// The call site's tool list reason, which must exist.
#[track_caller]
fn tools_reason(site: &CallSite) -> String {
    match &site.tools.completeness {
        Completeness::NotDetermined { reason } => reason.as_str().to_string(),
        Completeness::Complete => panic!("expected not determined, got {:?}", site.tools),
    }
}

#[test]
fn a_key_and_an_address_in_a_request_built_by_a_call_never_reach_a_reason_ts() {
    let source = format!(
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const ask = () => client.chat.completions.create(withKey("{KEY}", "{URL}"));
"#
    );
    never_in_output(&[("src/ask.ts", &source)]);
    let site = one("src/ask.ts", &source);
    tools_not_determined(&site, "`withKey(...)`");
}

#[test]
fn a_key_in_a_request_read_from_a_field_never_reaches_a_reason_js() {
    let source = format!(
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const ask = (settings) => client.chat.completions.create(settings["{KEY}"].request);
"#
    );
    never_in_output(&[("src/ask.js", &source)]);
    let site = one("src/ask.js", &source);
    let reason = tools_reason(&site);
    assert!(!reason.contains("settings["), "{reason}");
}

#[test]
fn tools_imported_from_an_address_never_name_it_ts() {
    let source = format!(
        r#"import OpenAI from "openai";
import {{ tools }} from "{URL}/tools.ts";
const client = new OpenAI();
export const ask = (messages) =>
  client.chat.completions.create({{ model: "acme-chat-1", messages, tools }});
"#
    );
    never_in_output(&[("src/ask.ts", &source)]);
    let site = one("src/ask.ts", &source);
    tools_not_determined(&site, "imported from another module");
}

#[test]
fn a_store_name_imported_from_an_address_never_names_it_ts() {
    let source = format!(
        r#"import {{ ChromaClient }} from "chromadb";
import {{ collectionName }} from "{URL}/config.ts";
const client = new ChromaClient();
export const get = () => client.getCollection({{ name: collectionName }}).then((c) => c.query({{}}));
"#
    );
    never_in_output(&[("src/search.ts", &source)]);
    let store = one_store("src/search.ts", &source);
    not_determined(&store.name, "another module");
}

#[test]
fn a_key_in_the_callee_a_model_object_is_passed_to_never_reaches_a_reason_py() {
    let source = format!(
        r#"from langchain_openai import ChatOpenAI

llm = ChatOpenAI(model="acme-chat-1")
getattr(registry, "{KEY}")(llm)
"#
    );
    never_in_output(&[("app/agent.py", &source)]);
    let site = one("app/agent.py", &source);
    tools_not_determined(&site, "is passed to a call");
}

#[test]
fn twin_a_request_built_by_a_named_call_names_the_call_ts() {
    let site = one(
        "src/ask.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const ask = (q: string) => client.chat.completions.create(buildRequest(q));
"#,
    );
    tools_not_determined(&site, "the result of `buildRequest(...)`");
}

#[test]
fn twin_a_model_object_passed_to_a_named_function_names_it_py() {
    let site = one(
        "app/agent.py",
        r#"from langchain_openai import ChatOpenAI

llm = ChatOpenAI(model="acme-chat-1")
register(llm)
"#,
    );
    tools_not_determined(&site, "is passed to `register`");
}

// ── A specifier that starts with `/` (#460 review, round 4) ─────────────────────────────────

#[test]
fn a_scheme_relative_import_never_names_its_host_ts() {
    let source = format!(
        r#"import OpenAI from "openai";
import {{ tools }} from "//{HOST}/tools.ts";
const client = new OpenAI();
export const ask = (messages) =>
  client.chat.completions.create({{ model: "acme-chat-1", messages, tools }});
"#
    );
    never_in_output(&[("src/ask.ts", &source)]);
    let site = one("src/ask.ts", &source);
    tools_not_determined(&site, "imported from another module");
}

#[test]
fn a_store_name_imported_scheme_relative_never_names_its_host_ts() {
    let source = format!(
        r#"import {{ ChromaClient }} from "chromadb";
import {{ collectionName }} from "//{HOST}/config.ts";
const client = new ChromaClient();
export const get = () => client.getCollection({{ name: collectionName }}).then((c) => c.query({{}}));
"#
    );
    never_in_output(&[("src/search.ts", &source)]);
    let store = one_store("src/search.ts", &source);
    not_determined(&store.name, "another module");
}

#[test]
fn a_scheme_relative_import_never_names_its_host_js() {
    let source = format!(
        r#"import OpenAI from "openai";
import {{ tools }} from "//{HOST}/tools.js";
const client = new OpenAI();
export const ask = (messages) =>
  client.chat.completions.create({{ model: "acme-chat-1", messages, tools }});
"#
    );
    never_in_output(&[("src/ask.js", &source)]);
    let site = one("src/ask.js", &source);
    tools_not_determined(&site, "imported from another module");
}

#[test]
fn an_absolute_path_import_is_another_module_js() {
    let site = one(
        "src/ask.js",
        r#"import OpenAI from "openai";
import { tools } from "/srv/acme-internal/tools.js";
const client = new OpenAI();
export const ask = (messages) =>
  client.chat.completions.create({ model: "acme-chat-1", messages, tools });
"#,
    );
    tools_not_determined(&site, "imported from another module");
    assert!(!tools_reason(&site).contains("acme-internal"));
}

#[test]
fn twin_a_relative_import_names_its_module_ts() {
    let site = one(
        "src/ask.ts",
        r#"import OpenAI from "openai";
import { tools } from "./tools";
const client = new OpenAI();
export const ask = (messages) =>
  client.chat.completions.create({ model: "acme-chat-1", messages, tools });
"#,
    );
    tools_not_determined(&site, "imported from ./tools");
}

#[test]
fn twin_a_package_import_names_its_module_js() {
    let site = one(
        "src/ask.js",
        r#"import OpenAI from "openai";
import { tools } from "@acme/agent-tools/support";
const client = new OpenAI();
export const ask = (messages) =>
  client.chat.completions.create({ model: "acme-chat-1", messages, tools });
"#,
    );
    tools_not_determined(&site, "imported from @acme/agent-tools/support");
}
