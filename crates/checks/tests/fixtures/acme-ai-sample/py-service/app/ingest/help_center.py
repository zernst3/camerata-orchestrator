"""Made-up ingest job of the Acme billing desk (acme-ai-sample, #460): writes the help center
articles into a vector store that the chat route reads."""

import chromadb

client = chromadb.PersistentClient(path="./acme-vectors")
articles = client.get_or_create_collection("acme-help-center")  # planted: store-written-by-ingest


def ingest(ids, texts):
    articles.add(ids=ids, documents=texts)
