from mistralai import Mistral

mistral = Mistral(api_key="")


def media(file):
    mistral.audio.speech.complete(model="acme-speech", input="Hello")
    mistral.audio.transcriptions.complete(model="acme-transcription", file=file)
    mistral.audio.transcriptions.stream(model="acme-transcription-stream", file=file)
    mistral.classifiers.moderate(model="acme-moderation", inputs=["Hello"])
    mistral.classifiers.moderate_chat(model="acme-moderation-chat", inputs=[])
    mistral.embeddings.create(model="acme-embedding", inputs=["Hello"])


async def later(file):
    await mistral.audio.speech.complete_async(model="acme-async-speech", input="Hello")
    await mistral.audio.transcriptions.complete_async(model="acme-async-transcription", file=file)
    await mistral.audio.transcriptions.stream_async(model="acme-async-transcription-stream", file=file)
    await mistral.classifiers.moderate_async(model="acme-async-moderation", inputs=["Hello"])
    await mistral.classifiers.moderate_chat_async(model="acme-async-moderation-chat", inputs=[])
