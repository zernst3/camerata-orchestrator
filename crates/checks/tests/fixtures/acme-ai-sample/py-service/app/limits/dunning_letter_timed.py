"""Made-up payment reminder of the Acme billing desk, bounded (acme-ai-sample, #382): this one call
gets more time than the others, and it still ends."""

from openai import OpenAI

client = OpenAI(timeout=30)


def timed_dunning_letter(customer):
    return client.with_options(timeout=120).responses.create(  # planted: limits-time-limit-turned-off-twin
        model="acme-chat-large-2",
        input=f"Write a payment reminder to {customer}",
        max_output_tokens=900,
    )
