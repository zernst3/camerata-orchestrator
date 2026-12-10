from openai import OpenAI

CONFIG = {KEY: "acme-x"}

OpenAI().chat.completions.create(model=CONFIG["model"], messages=[])
