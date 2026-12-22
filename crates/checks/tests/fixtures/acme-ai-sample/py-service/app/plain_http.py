"""The Acme reply drafter over plain HTTP: a made-up module (acme-ai-sample, #723) that calls the
model API with httpx, no SDK."""

import os

import httpx

DRAFT_MODEL = "acme-draft-medium-1"


def draft(text):
    httpx.post("/api/draft-log", json={})  # planted: no-entry-twin-of-py-provider-http-call
    return httpx.post(  # planted: py-provider-http-call
        "https://api.anthropic.com/v1/messages",
        headers={"x-api-key": os.environ["ACME_MODEL_KEY"]},
        json={"model": DRAFT_MODEL, "max_tokens": 200, "messages": [{"role": "user", "content": text}]},
    )
