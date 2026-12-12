//! Vector stores in Python, each case with a twin that yields nothing.

use super::*;

#[test]
fn pinecone_index_queried_only_is_read_py() {
    let store = one_store(
        "app/search.py",
        r#"from pinecone import Pinecone

pc = Pinecone()
index = pc.Index("acme-docs")

def search(vector):
    return index.query(vector=vector, top_k=5)
"#,
    );
    assert_eq!(store.library, "pinecone");
    assert_eq!(name(&store), Some("acme-docs"));
    assert_eq!(access(&store), Some(StoreAccess::Read));
    assert_eq!(store.location().line, 4);
}

#[test]
fn twin_no_store_library_is_no_store_py() {
    let found = stores(&[(
        "app/search.py",
        r#"from acme.vectors import Pinecone

pc = Pinecone()
index = pc.Index("acme-docs")
index.query(vector=[], top_k=5)
"#,
    )]);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn chroma_collection_queried_and_added_to_is_read_and_write_py() {
    let store = one_store(
        "app/kb.py",
        r#"import chromadb

client = chromadb.PersistentClient(path="./chroma")
faq = client.get_or_create_collection(name="acme-faq")

def ingest(ids, docs):
    faq.add(ids=ids, documents=docs)

def search(text):
    return faq.query(query_texts=[text], n_results=3)
"#,
    );
    assert_eq!(store.library, "chromadb");
    assert_eq!(name(&store), Some("acme-faq"));
    assert_eq!(access(&store), Some(StoreAccess::ReadWrite));
}

#[test]
fn qdrant_upsert_only_is_write_py() {
    let store = one_store(
        "app/ingest.py",
        r#"from qdrant_client import QdrantClient

client = QdrantClient(url="http://localhost:6333")

def ingest(points):
    client.upsert(collection_name="acme-products", points=points)
"#,
    );
    assert_eq!(store.library, "qdrant_client");
    assert_eq!(name(&store), Some("acme-products"));
    assert_eq!(access(&store), Some(StoreAccess::Write));
}

#[test]
fn qdrant_query_points_is_read_py() {
    let store = one_store(
        "app/search.py",
        r#"from qdrant_client import QdrantClient

client = QdrantClient()

def search(vector):
    return client.query_points("acme-products", query=vector, limit=5)
"#,
    );
    assert_eq!(name(&store), Some("acme-products"));
    assert_eq!(access(&store), Some(StoreAccess::Read));
}

#[test]
fn weaviate_collection_queried_is_read_py() {
    let store = one_store(
        "app/search.py",
        r#"import weaviate

client = weaviate.connect_to_local()
articles = client.collections.get("Article")

def search(text):
    return articles.query.near_text(query=text, limit=3)
"#,
    );
    assert_eq!(store.library, "weaviate");
    assert_eq!(name(&store), Some("Article"));
    assert_eq!(access(&store), Some(StoreAccess::Read));
}

#[test]
fn a_collection_name_from_a_variable_assigned_twice_is_not_determined_py() {
    let store = one_store(
        "app/search.py",
        r#"import chromadb
import os

client = chromadb.HttpClient()
name = "acme-a"
name = os.environ["COLLECTION"]
col = client.get_collection(name)
col.query(query_texts=["x"])
"#,
    );
    assert!(store.name.reason().is_some(), "{:?}", store.name);
}

#[test]
fn langchain_pinecone_from_existing_index_with_retriever_is_read_py() {
    let store = one_store(
        "app/rag.py",
        r#"from langchain_pinecone import PineconeVectorStore
from langchain_openai import OpenAIEmbeddings

store = PineconeVectorStore.from_existing_index(index_name="acme-docs", embedding=OpenAIEmbeddings())
retriever = store.as_retriever()

def answer(q):
    return retriever.invoke(q)
"#,
    );
    assert_eq!(name(&store), Some("acme-docs"));
    assert_eq!(access(&store), Some(StoreAccess::Read));
}

#[test]
fn a_store_module_imported_with_no_client_read_is_not_determined_py() {
    let store = one_store(
        "app/store.py",
        r#"import pinecone

def make(factory):
    return factory(pinecone)
"#,
    );
    not_determined(&store.name, "pinecone");
}

#[test]
fn a_client_stored_on_self_is_not_dropped_py() {
    let found = stores(&[(
        "app/repo.py",
        r#"from qdrant_client import QdrantClient

class Repo:
    def __init__(self):
        self.client = QdrantClient()

    def search(self, v):
        return self.client.search("acme-products", query_vector=v)
"#,
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].access.reason().is_some(), "{:?}", found[0].access);
}
