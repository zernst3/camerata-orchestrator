"""Made-up refund classifier of the Acme billing desk (acme-ai-sample, #458): the model id comes
from an environment variable with a default in the code."""

import os

from google import genai

client = genai.Client()


def classify(request_text):
    client.models.list()  # planted: no-entry-twin-of-py-env-default-model-id
    return client.models.generate_content(  # planted: py-env-default-model-id
        model=os.getenv("ACME_CLASSIFY_MODEL", "acme-flash-lite-1"),
        contents=request_text,
    )
