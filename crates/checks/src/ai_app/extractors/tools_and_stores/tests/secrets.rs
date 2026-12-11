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
