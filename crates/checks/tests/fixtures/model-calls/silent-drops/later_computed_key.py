from openai import OpenAI

SETTINGS = {"chat_model": "acme-a", KEY: "acme-b"}

OpenAI().chat.completions.create(model=SETTINGS["chat_model"], messages=[])
