"""Made-up invoice explainer of the Acme billing desk (acme-ai-sample, #458): the model id is a
module-level constant in the same file."""

from openai import OpenAI

EXPLAIN_MODEL = "acme-chat-medium-4"

client = OpenAI()


def explain(invoice_text):
    client.models.list()  # planted: no-entry-twin-of-py-constant-model-id
    return client.chat.completions.create(  # planted: py-constant-model-id
        model=EXPLAIN_MODEL,
        messages=[{"role": "user", "content": invoice_text}],
    )
