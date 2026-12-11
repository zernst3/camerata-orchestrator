import openai
from openai import AsyncOpenAI, OpenAI

client = OpenAI()
async_client = AsyncOpenAI()


def media(file):
    client.images.generate(model="acme-image-generate", prompt="a lighthouse")
    client.images.edit(model="acme-image-edit", image=file, prompt="add a boat")
    client.images.create_variation(model="acme-image-variation", image=file)
    client.audio.speech.create(model="acme-speech", voice="alloy", input="Hello")
    client.audio.transcriptions.create(model="acme-transcription", file=file)
    client.audio.translations.create(model="acme-translation", file=file)
    client.embeddings.create(model="acme-embedding", input="Hello")
    client.moderations.create(model="acme-moderation", input="Hello")
    openai.images.generate(model="acme-module-image", prompt="a lighthouse")


async def later(file):
    await async_client.audio.transcriptions.create(model="acme-async-transcription", file=file)
