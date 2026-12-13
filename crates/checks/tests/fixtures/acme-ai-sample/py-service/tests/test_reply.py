"""Made-up test of the Acme billing desk (acme-ai-sample, #458). The negative twin of the Python
cases: a model call in test code is not part of the product, so the map has no entry for it."""

from openai import OpenAI


def test_reply_shape():
    reply = OpenAI().chat.completions.create(model="acme-chat-large-2", messages=[])
    assert reply is not None
