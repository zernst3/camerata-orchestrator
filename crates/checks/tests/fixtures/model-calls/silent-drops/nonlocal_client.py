from openai import OpenAI
from anthropic import Anthropic


def reply(kind):
    client = OpenAI()

    def switch():
        nonlocal client
        client = Anthropic()

    if kind == "anthropic":
        switch()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])
