from mistralai import Mistral

mistral = Mistral(api_key="")


def voices():
    mistral.audio.voices.create(name="acme-voice")
    mistral.audio.voices.search()
