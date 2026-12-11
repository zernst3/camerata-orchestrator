from openai import OpenAI

SETTINGS = {KEY: "acme-x", 1: "acme-y", "chat_model": "acme-a"}

OpenAI().chat.completions.create(model=SETTINGS["chat_model"], messages=[])
