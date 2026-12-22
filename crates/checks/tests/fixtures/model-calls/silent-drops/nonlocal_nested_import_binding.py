from openai import OpenAI
from anthropic import Anthropic

client = OpenAI()


def outer_if(flag):
    if flag:
        import anthropic as client

    def switch():
        nonlocal client
        client = Anthropic()

    switch()
    return client.messages.create(model="acme-if-import", max_tokens=5, messages=[])


def outer_try():
    try:
        from anthropic import Anthropic as client
    except ImportError:
        pass

    def switch():
        nonlocal client
        client = Anthropic()

    switch()
    return client.messages.create(model="acme-try-import", max_tokens=5, messages=[])
