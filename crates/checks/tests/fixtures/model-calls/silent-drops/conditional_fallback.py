from openai import OpenAI


def reply(opts):
    client = opts.client or OpenAI()
    return client.chat.completions.create(model="acme-or-1", messages=[])
