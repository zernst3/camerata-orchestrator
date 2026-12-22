from openai import OpenAI
from anthropic import Anthropic

client = OpenAI()


def outer_import():
    import client

    def switch():
        nonlocal client
        client = Anthropic()

    switch()
    return client.messages.create(model="acme-plain-import", max_tokens=5, messages=[])


def outer_from_import():
    from myapp import client

    def switch():
        nonlocal client
        client = Anthropic()

    switch()
    return client.messages.create(model="acme-from-import", max_tokens=5, messages=[])
