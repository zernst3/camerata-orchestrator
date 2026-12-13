from langchain_openai import OpenAIClient

c = OpenAIClient()
c.chat.completions.create(model="acme-chat-1", messages=[])
OpenAIClient().chat.completions.create(model="acme-chat-2", messages=[])
