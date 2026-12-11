from anthropic import Anthropic

client = Anthropic()


def none():
    client.images.generate(model="acme-image", prompt="x")
    client.audio.speech.create(model="acme-speech", input="x")
    client.embeddings.create(model="acme-embedding", input="x")
    client.moderations.create(model="acme-moderation", input="x")
