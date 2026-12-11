//! Vector stores in TypeScript and JavaScript, each case with a twin that yields nothing.

use super::*;

// ── Pinecone ────────────────────────────────────────────────────────────────────────────────────

#[test]
fn pinecone_index_queried_only_is_read_ts() {
    let store = one_store(
        "src/search.ts",
        r#"import { Pinecone } from "@pinecone-database/pinecone";
const pc = new Pinecone();
const index = pc.index("acme-docs");
export async function search(vector: number[]) {
  return index.query({ vector, topK: 5 });
}
"#,
    );
    assert_eq!(store.library, "@pinecone-database/pinecone");
    assert_eq!(name(&store), Some("acme-docs"));
    assert_eq!(access(&store), Some(StoreAccess::Read));
    assert_eq!(store.location().line, 3);
}

#[test]
fn twin_pinecone_in_a_comment_and_a_string_is_no_store_ts() {
    let found = stores(&[(
        "src/search.ts",
        r#"// import { Pinecone } from "@pinecone-database/pinecone";
const note = "new Pinecone().index('acme-docs').query()";
export const search = () => note;
"#,
    )]);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn pinecone_upsert_and_query_is_read_and_write_js() {
    let store = one_store(
        "src/rag.js",
        r#"import { Pinecone } from "@pinecone-database/pinecone";
const pc = new Pinecone({ apiKey: process.env.PINECONE_API_KEY });
export async function ingest(records) {
  await pc.index("acme-docs").namespace("faq").upsert(records);
}
export async function search(vector) {
  return pc.index("acme-docs").query({ vector, topK: 3 });
}
"#,
    );
    assert_eq!(name(&store), Some("acme-docs"));
    assert_eq!(access(&store), Some(StoreAccess::ReadWrite));
}

#[test]
fn a_store_written_in_one_file_and_read_in_another_is_one_entry_ts() {
    let found = stores(&[
        (
            "src/jobs/ingest.ts",
            r#"import { Pinecone } from "@pinecone-database/pinecone";
const pc = new Pinecone();
export const ingest = (records: any[]) => pc.index("acme-docs").upsert(records);
"#,
        ),
        (
            "src/routes/chat.ts",
            r#"import { Pinecone } from "@pinecone-database/pinecone";
const pc = new Pinecone();
export const search = (vector: number[]) => pc.index("acme-docs").query({ vector, topK: 3 });
"#,
        ),
    ]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(access(&found[0]), Some(StoreAccess::ReadWrite));
    assert_eq!(found[0].location().file.as_str(), "src/jobs/ingest.ts");
}

#[test]
fn an_index_name_from_a_parameter_is_not_determined_js() {
    let store = one_store(
        "src/search.js",
        r#"import { Pinecone } from "@pinecone-database/pinecone";
const pc = new Pinecone();
export async function search(indexName, vector) {
  return pc.index(indexName).query({ vector, topK: 3 });
}
"#,
    );
    not_determined(&store.name, "parameter");
    assert_eq!(access(&store), Some(StoreAccess::Read));
}

#[test]
fn an_index_handed_to_another_function_leaves_access_not_determined_ts() {
    let store = one_store(
        "src/search.ts",
        r#"import { Pinecone } from "@pinecone-database/pinecone";
import { runQuery } from "./query";
const pc = new Pinecone();
export const search = () => runQuery(pc.index("acme-docs"));
"#,
    );
    assert_eq!(name(&store), Some("acme-docs"));
    assert!(store.access.reason().is_some(), "{:?}", store.access);
}

// ── Chroma ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn chroma_collection_added_to_is_write_ts() {
    let store = one_store(
        "src/ingest.ts",
        r#"import { ChromaClient } from "chromadb";
const client = new ChromaClient({ path: "http://localhost:8000" });
export async function ingest(ids: string[], documents: string[]) {
  const collection = await client.getOrCreateCollection({ name: "acme-faq" });
  await collection.add({ ids, documents });
}
"#,
    );
    assert_eq!(store.library, "chromadb");
    assert_eq!(name(&store), Some("acme-faq"));
    assert_eq!(access(&store), Some(StoreAccess::Write));
}

#[test]
fn twin_another_package_with_the_same_method_names_is_no_store_js() {
    let found = stores(&[(
        "src/ingest.js",
        r#"import { ChromaClient } from "./fake-chroma";
const client = new ChromaClient();
export async function ingest() {
  const collection = await client.getOrCreateCollection({ name: "acme-faq" });
  await collection.add({ ids: [] });
}
"#,
    )]);
    assert!(found.is_empty(), "{found:#?}");
}

// ── Qdrant ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn qdrant_search_is_read_ts() {
    let store = one_store(
        "src/search.ts",
        r#"import { QdrantClient } from "@qdrant/js-client-rest";
const client = new QdrantClient({ url: process.env.QDRANT_URL });
export const search = (vector: number[]) => client.search("acme-products", { vector, limit: 5 });
"#,
    );
    assert_eq!(name(&store), Some("acme-products"));
    assert_eq!(access(&store), Some(StoreAccess::Read));
}

#[test]
fn an_unlisted_method_on_a_store_client_is_not_followed_js() {
    let store = one_store(
        "src/search.js",
        r#"import { QdrantClient } from "@qdrant/js-client-rest";
const client = new QdrantClient();
export const search = (vector) => client.acmeHelper("acme-products", vector);
"#,
    );
    assert!(store.access.reason().is_some(), "{:?}", store.access);
}

#[test]
fn twin_a_client_with_no_store_opened_says_so_ts() {
    let store = one_store(
        "src/admin.ts",
        r#"import { QdrantClient } from "@qdrant/js-client-rest";
const client = new QdrantClient();
export const list = () => client.getCollections();
"#,
    );
    not_determined(&store.name, "no store is opened");
}

// ── LangChain ───────────────────────────────────────────────────────────────────────────────────

#[test]
fn langchain_chroma_from_documents_is_write_and_retriever_is_read_ts() {
    let store = one_store(
        "src/rag.ts",
        r#"import { Chroma } from "@langchain/community/vectorstores/chroma";
import { OpenAIEmbeddings } from "@langchain/openai";
export async function build(docs: any[]) {
  const store = await Chroma.fromDocuments(docs, new OpenAIEmbeddings(), { collectionName: "acme-kb" });
  return store.asRetriever();
}
"#,
    );
    assert_eq!(name(&store), Some("acme-kb"));
    assert_eq!(access(&store), Some(StoreAccess::ReadWrite));
}

// ── The import net ──────────────────────────────────────────────────────────────────────────────

#[test]
fn a_store_module_imported_with_no_client_read_is_not_determined_js() {
    let store = one_store(
        "src/store.js",
        r#"import * as pine from "@pinecone-database/pinecone";
export const make = (factory) => factory(pine);
"#,
    );
    not_determined(&store.name, "@pinecone-database/pinecone");
    assert!(store.access.reason().is_some());
}

#[test]
fn twin_a_type_only_import_is_no_store_ts() {
    let found = stores(&[(
        "src/types.ts",
        r#"import type { Index } from "@pinecone-database/pinecone";
export type Holder = { index: Index };
"#,
    )]);
    assert!(found.is_empty(), "{found:#?}");
}
