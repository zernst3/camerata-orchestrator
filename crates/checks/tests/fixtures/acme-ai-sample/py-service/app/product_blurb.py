"""Made-up product blurb writer of the Acme shop (acme-ai-sample, #461): the negative twin of the
chat route. Only a product title reaches the model, which no name hint covers."""

from openai import OpenAI

from .db import Product, get_session

client = OpenAI()


def blurb(product_id):
    product = get_session().query(Product).get(product_id)
    return client.chat.completions.create(
        model="acme-chat-small-3",
        messages=[{"role": "user", "content": f"Write a blurb for {product.title}"}],  # planted: inputs-title-only-twin
    )


def list_models():
    return client.models.list()  # planted: no-entry-twin-of-inputs-title-only-twin
