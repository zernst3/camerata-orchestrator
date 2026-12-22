"""Made-up tone check of the Acme help desk, bounded (acme-ai-sample, #382)."""

import os

import requests

MODEL_API = "https://api.openai.com/v1/chat/completions"
TIME_LIMIT = (5, 30)


def timed_tone(text):
    payload = {
        "model": "acme-chat-small-1",
        "messages": [{"role": "user", "content": text}],
        "max_tokens": 20,
    }
    headers = {"Authorization": f"Bearer {os.environ['ACME_MODEL_KEY']}"}
    reply = requests.post(MODEL_API, json=payload, headers=headers, timeout=TIME_LIMIT)  # planted: limits-plain-request-no-time-limit-twin
    return reply.json()
