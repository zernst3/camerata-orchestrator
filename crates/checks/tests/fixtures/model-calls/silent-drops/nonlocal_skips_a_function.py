from openai import OpenAI
from anthropic import Anthropic


def reply(kind):
    client = OpenAI()

    def middle():
        def switch():
            nonlocal client
            client = Anthropic()

        switch()

    if kind == "anthropic":
        middle()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])
