//! Which stores a call retrieves from: those read in the call's own function.

use super::*;

#[test]
fn a_call_in_the_function_that_reads_the_store_links_it_ts() {
    let inv = inventory(&[(
        "src/routes/chat.ts",
        r#"import OpenAI from "openai";
import { Pinecone } from "@pinecone-database/pinecone";
const client = new OpenAI();
const index = new Pinecone().index("acme-docs");
export async function chat(vector: number[]) {
  const hits = await index.query({ vector, topK: 3 });
  return client.chat.completions.create({ model: "acme-chat-4", messages: [{ role: "user", content: String(hits) }] });
}
export async function plain() {
  return client.chat.completions.create({ model: "acme-chat-4", messages: [] });
}
"#,
    )]);
    let store = &inv.map.vector_stores()[0];
    let sites = inv.map.call_sites();
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[0].vector_stores.items, vec![store.id().clone()]);
    assert!(sites[1].vector_stores.items.is_empty());
    assert!(!sites[1].vector_stores.is_complete());
}

#[test]
fn a_call_in_the_function_that_reads_the_store_links_it_py() {
    let inv = inventory(&[(
        "app/chat.py",
        r#"import chromadb
from openai import OpenAI

client = OpenAI()
faq = chromadb.PersistentClient().get_collection("acme-faq")

def chat(question):
    hits = faq.query(query_texts=[question])
    return client.chat.completions.create(model="acme-chat-4", messages=[{"role": "user", "content": str(hits)}])
"#,
    )]);
    let store = &inv.map.vector_stores()[0];
    let site = &inv.map.call_sites()[0];
    assert_eq!(site.vector_stores.items, vec![store.id().clone()]);
}

#[test]
fn twin_a_write_in_the_same_function_is_not_a_retrieval_js() {
    let inv = inventory(&[(
        "src/jobs/ingest.js",
        r#"import OpenAI from "openai";
import { Pinecone } from "@pinecone-database/pinecone";
const client = new OpenAI();
const index = new Pinecone().index("acme-docs");
export async function ingest(text) {
  const e = await client.embeddings.create({ model: "acme-embed-3", input: text });
  await index.upsert([{ id: "1", values: e.data[0].embedding }]);
  return client.chat.completions.create({ model: "acme-chat-4", messages: [] });
}
"#,
    )]);
    for site in inv.map.call_sites() {
        assert!(site.vector_stores.items.is_empty(), "{site:#?}");
    }
}

#[test]
fn with_no_store_in_the_repository_every_list_is_complete_and_empty_py() {
    let site = one(
        "app/chat.py",
        r#"from openai import OpenAI

client = OpenAI()
reply = client.chat.completions.create(model="acme-chat-4", messages=[])
"#,
    );
    assert!(site.vector_stores.is_complete(), "{:?}", site.vector_stores);
    assert!(site.vector_stores.items.is_empty());
    no_tools(&site);
}

#[test]
fn twin_with_no_tools_or_stores_the_map_has_no_store_lines_ts() {
    let inv = inventory(&[(
        "src/chat.ts",
        r#"import OpenAI from "openai";
const client = new OpenAI();
export const ask = () => client.chat.completions.create({ model: "acme-chat-4", messages: [] });
"#,
    )]);
    assert!(inv.map.vector_stores().is_empty());
    let site = &inv.map.call_sites()[0];
    no_tools(site);
    assert!(site.vector_stores.is_complete());
}

// ── A store file the scan could not read (#460 review, round 1, must-fix 2) ──────────────────

/// A list nested past the walkers' depth limit, so the file cannot be parsed.
pub(super) fn too_deep() -> String {
    let depth = crate::extract::nesting::MAX_TREE_NESTING + 600;
    format!("{}1{}", "[".repeat(depth), "]".repeat(depth))
}

/// The one call's retrieval list is not complete and names the unread file.
#[track_caller]
fn retrieval_not_complete(files: &[(&str, &str)], call_file: &str, unread_file: &str) {
    let inv = inventory(files);
    let unread: Vec<&str> = inv.unread.iter().map(|u| u.file.as_str()).collect();
    assert!(unread.contains(&unread_file), "unread: {unread:?}");
    let site = inv
        .map
        .call_sites()
        .iter()
        .find(|s| s.location().file.as_str() == call_file)
        .expect("the call site");
    match &site.vector_stores.completeness {
        Completeness::NotDetermined { reason } => assert!(
            reason.as_str().contains(unread_file),
            "the reason should name {unread_file}: {:?}",
            reason.as_str()
        ),
        Completeness::Complete => panic!(
            "a store file was unread, yet the call's retrieval list is complete: {:?}",
            site.vector_stores
        ),
    }
}

/// The one call's retrieval list is complete and empty.
#[track_caller]
fn retrieval_complete_and_empty(files: &[(&str, &str)]) {
    let inv = inventory(files);
    let site = &inv.map.call_sites()[0];
    assert!(site.vector_stores.is_complete(), "{:?}", site.vector_stores);
    assert!(site.vector_stores.items.is_empty());
}

pub(super) const CHAT_PY: &str = r#"from openai import OpenAI

client = OpenAI()

def chat(question):
    return client.chat.completions.create(model="acme-chat-4", messages=[])
"#;

pub(super) const CHAT_TS: &str = r#"import OpenAI from "openai";
const client = new OpenAI();
export const chat = () => client.chat.completions.create({ model: "acme-chat-4", messages: [] });
"#;

#[test]
fn an_unread_store_file_leaves_retrieval_not_complete_py() {
    let store = format!("import chromadb\n\nx = {}\n", too_deep());
    retrieval_not_complete(
        &[("app/chat.py", CHAT_PY), ("app/store.py", &store)],
        "app/chat.py",
        "app/store.py",
    );
}

#[test]
fn an_unread_store_file_leaves_retrieval_not_complete_ts() {
    let store = format!(
        "import {{ ChromaClient }} from \"chromadb\";\nexport const x = {};\n",
        too_deep()
    );
    retrieval_not_complete(
        &[("src/chat.ts", CHAT_TS), ("src/store.ts", &store)],
        "src/chat.ts",
        "src/store.ts",
    );
}

#[test]
fn an_unread_store_file_leaves_retrieval_not_complete_js() {
    let store = format!(
        "import {{ Pinecone }} from \"@pinecone-database/pinecone\";\nexport const x = {};\n",
        too_deep()
    );
    retrieval_not_complete(
        &[("src/chat.ts", CHAT_TS), ("src/store.js", &store)],
        "src/chat.ts",
        "src/store.js",
    );
}

#[test]
fn twin_a_readable_file_with_no_store_keeps_retrieval_complete_py() {
    retrieval_complete_and_empty(&[("app/chat.py", CHAT_PY), ("app/store.py", "x = [[1]]\n")]);
}

#[test]
fn twin_a_readable_file_with_no_store_keeps_retrieval_complete_ts() {
    retrieval_complete_and_empty(&[
        ("src/chat.ts", CHAT_TS),
        ("src/store.ts", "export const x = [[1]];\n"),
    ]);
}

// ── The map's store list says whether it is whole (saved map version 6) ──────────────────────

#[test]
fn a_scanned_repository_with_no_store_has_a_complete_store_list_py() {
    let inv = inventory(&[("app/chat.py", CHAT_PY)]);
    assert!(inv.map.vector_stores().is_empty());
    assert_eq!(inv.map.vector_stores_status(), &Completeness::Complete);
}

#[test]
fn a_scanned_repository_with_a_store_has_a_complete_store_list_ts() {
    let inv = inventory(&[
        ("src/chat.ts", CHAT_TS),
        (
            "src/store.ts",
            "import { ChromaClient } from \"chromadb\";\nconst client = new ChromaClient();\nexport const faq = () => client.getCollection({ name: \"acme-faq\" }).then((c) => c.query({}));\n",
        ),
    ]);
    assert_eq!(inv.map.vector_stores().len(), 1);
    assert_eq!(inv.map.vector_stores_status(), &Completeness::Complete);
}

#[test]
fn an_unread_store_file_leaves_the_store_list_not_complete_js() {
    let store = format!(
        "import {{ Pinecone }} from \"@pinecone-database/pinecone\";\nexport const x = {};\n",
        too_deep()
    );
    let inv = inventory(&[("src/chat.ts", CHAT_TS), ("src/store.js", &store)]);
    match inv.map.vector_stores_status() {
        Completeness::NotDetermined { reason } => {
            assert!(reason.as_str().contains("src/store.js"), "{reason:?}")
        }
        Completeness::Complete => panic!("an unread store file, yet the store list is whole"),
    }
}
