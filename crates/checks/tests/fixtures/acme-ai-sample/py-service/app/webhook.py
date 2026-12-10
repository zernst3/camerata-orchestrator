"""Made-up webhook handler of the Acme billing desk (acme-ai-sample, #786): server code."""

import anthropic

client = anthropic.Anthropic()


def classify_event(text):
    return client.messages.create(  # planted: runtime-py-server
        model="acme-chat-large-2",
        max_tokens=50,
        messages=[{"role": "user", "content": text}],
    )
