from openai import OpenAI
from anthropic import Anthropic


def reply():
    client = OpenAI()

    def other():
        client = Anthropic()
        return client

    other()
    return client.chat.completions.create(model="acme-chat-1", messages=[])
