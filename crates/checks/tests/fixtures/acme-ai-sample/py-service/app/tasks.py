"""Made-up queue tasks of the Acme billing desk (acme-ai-sample, #786): a Celery worker."""

import anthropic
from celery import shared_task

client = anthropic.Anthropic()


@shared_task
def nightly_digest(text):
    client.models.list()  # planted: no-entry-twin-of-runtime-py-worker-celery
    return client.messages.create(  # planted: runtime-py-worker-celery
        model="acme-chat-large-2",
        max_tokens=400,
        messages=[{"role": "user", "content": text}],
    )
