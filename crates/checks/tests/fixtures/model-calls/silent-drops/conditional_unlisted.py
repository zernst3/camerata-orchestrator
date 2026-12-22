from openai import OpenAI
from anthropic import AnthropicNext


def reply(kind):
    client = OpenAI() if kind else AnthropicNext()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])


def future(kind):
    client = OpenAI() if kind else AnthropicNext()
    return client.acmeFuture.generate(model="acme-sonnet-2")
