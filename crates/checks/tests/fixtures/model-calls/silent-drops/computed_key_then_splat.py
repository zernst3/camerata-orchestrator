from openai import OpenAI

CONFIG = {KEY: "acme-x", **OTHER}

OpenAI().chat.completions.create(model=CONFIG["model"], messages=[])
