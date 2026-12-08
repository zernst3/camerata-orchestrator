"""Made-up second opinion of the Acme billing desk (acme-ai-sample, #458): two SDKs in one file
give two entries, each with its own provider."""

from mistralai import Mistral
from openai import OpenAI

mistral = Mistral(api_key="acme-not-a-real-key")
openai_client = OpenAI()


def second_opinion(question):
    first = mistral.chat.complete(  # planted: two-sdks-mistral
        model="acme-small-1",
        messages=[{"role": "user", "content": question}],
    )
    second = openai_client.responses.create(  # planted: two-sdks-openai
        model="acme-chat-large-2",
        input=question,
    )
    return first, second
