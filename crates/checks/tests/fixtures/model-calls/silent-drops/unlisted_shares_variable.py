from openai import OpenAI
from anthropic import AnthropicNext


def reply(kind):
    client = OpenAI()
    if kind == "next":
        client = AnthropicNext()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])


def chat(kind):
    client = OpenAI()
    if kind == "next":
        client = AnthropicNext()
    return client.chat.completions.create(model="acme-chat-1", messages=[])
