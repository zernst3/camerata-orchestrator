"""Made-up chat route of the Acme billing desk (acme-ai-sample, #460): retrieves help center
articles from the vector store the ingest job writes, then asks the model."""

import chromadb
from openai import OpenAI

store = chromadb.PersistentClient(path="./acme-vectors")
client = OpenAI()


def help_chat(question):
    hits = store.get_collection("acme-help-center").query(query_texts=[question], n_results=3)
    context = "\n".join(hits["documents"][0])
    return client.chat.completions.create(  # planted: store-read-by-chat-route
        model="acme-chat-small-1",
        messages=[{"role": "user", "content": context + "\n\n" + question}],
    )
