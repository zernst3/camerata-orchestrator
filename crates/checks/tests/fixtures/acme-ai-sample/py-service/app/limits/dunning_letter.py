"""Made-up payment reminder of the Acme billing desk (acme-ai-sample, #382). Long letters ran into
the library's time limit once, so somebody switched it off for the whole client."""

from openai import OpenAI

client = OpenAI(timeout=None)


def dunning_letter(customer):
    return client.responses.create(  # planted: limits-time-limit-turned-off
        model="acme-chat-large-2",
        input=f"Write a payment reminder to {customer}",
        max_output_tokens=900,
    )
