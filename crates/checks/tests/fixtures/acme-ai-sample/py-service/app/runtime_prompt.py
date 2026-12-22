"""Made-up triage helper of the Acme billing desk (acme-ai-sample, #459): the system prompt is
read from the environment at runtime, so it lives outside the repository."""

import os

import anthropic

client = anthropic.Anthropic()


def triage(ticket_text):
    return client.messages.create(
        model="acme-chat-large-2",
        max_tokens=200,
        system=os.environ.get("ACME_TRIAGE_PROMPT"),  # planted: prompt-loaded-at-runtime
        messages=[{"role": "user", "content": "Triage the attached ticket."}],
    )


def list_models():
    return client.models.list()  # planted: no-entry-twin-of-prompt-loaded-at-runtime
