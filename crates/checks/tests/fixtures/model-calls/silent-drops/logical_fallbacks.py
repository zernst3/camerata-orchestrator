from openai import OpenAI


def either(opts):
    client = opts.client or OpenAI()
    return client.chat.completions.create(model="acme-fallback-py-or", messages=[])


def guard(opts):
    client = opts.client and OpenAI()
    return client.chat.completions.create(model="acme-fallback-py-and", messages=[])
