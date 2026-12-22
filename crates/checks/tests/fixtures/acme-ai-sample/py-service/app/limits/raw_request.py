"""Made-up tone check of the Acme help desk (acme-ai-sample, #382), with no library in between."""

import os

import requests

MODEL_API = "https://api.openai.com/v1/chat/completions"


def tone(text):
    payload = {
        "model": "acme-chat-small-1",
        "messages": [{"role": "user", "content": text}],
        "max_tokens": 20,
    }
    headers = {"Authorization": f"Bearer {os.environ['ACME_MODEL_KEY']}"}
    return requests.post(MODEL_API, json=payload, headers=headers).json()  # planted: limits-plain-request-no-time-limit
