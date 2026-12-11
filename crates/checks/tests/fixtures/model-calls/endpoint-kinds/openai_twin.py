from openai import OpenAI
from acme_gallery import Gallery

client = OpenAI()
gallery = Gallery()


def manage(consent):
    client.audio.voices.create(name="acme-voice")
    client.audio.voice_consents.retrieve(consent)
    client.content_provenance_checks.create(url="https://example.com/a.png")
    gallery.images.generate(model="acme-not-a-model", prompt="x")
