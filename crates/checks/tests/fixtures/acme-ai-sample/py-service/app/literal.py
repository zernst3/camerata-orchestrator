"""Made-up answer drafter of the Acme billing desk (acme-ai-sample, #458): a literal model id."""

import anthropic

client = anthropic.Anthropic()


def draft_answer(question):
    client.models.list()  # planted: no-entry-twin-of-py-literal-model-id
    return client.messages.create(  # planted: py-literal-model-id
        model="acme-chat-large-2",
        max_tokens=400,
        messages=[{"role": "user", "content": question}],
    )
