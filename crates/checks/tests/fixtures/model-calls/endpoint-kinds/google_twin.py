from google import genai

client = genai.Client()


def look():
    client.models.get(model="acme-image-generate")
    client.models.list()
