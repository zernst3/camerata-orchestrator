"""Made-up second opinion of the Acme billing desk (acme-ai-sample, #458): two SDKs in one file
give two entries, each with its own provider."""

from mistralai import Mistral
from openai import OpenAI

mistral = Mistral(api_key="acme-not-a-real-key")
openai_client = OpenAI()


def second_opinion(question):
    mistral.models.list()  # planted: no-entry-twin-of-two-sdks-mistral
    first = mistral.chat.complete(  # planted: two-sdks-mistral
        model="acme-small-1",
        messages=[{"role": "user", "content": question}],
    )
    openai_client.models.list()  # planted: no-entry-twin-of-two-sdks-openai
    second = openai_client.responses.create(  # planted: two-sdks-openai
        model="acme-chat-large-2",
        input=question,
    )
    return first, second
