from openai import OpenAI
from anthropic import Anthropic

client = OpenAI()


def outer_import():
    import anthropic as client

    def switch():
        nonlocal client
        client = Anthropic()

    switch()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])


def outer_from_import():
    from anthropic import Anthropic as client

    def switch():
        nonlocal client
        client = Anthropic()

    switch()
    return client.messages.create(model="acme-sonnet-2", max_tokens=5, messages=[])
