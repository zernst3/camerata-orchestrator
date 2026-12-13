from google import genai

client = genai.Client()


def media(image):
    client.models.generate_images(model="acme-image-generate", prompt="a lighthouse")
    client.models.edit_image(model="acme-image-edit", prompt="add a boat", reference_images=[])
    client.models.upscale_image(model="acme-image-upscale", image=image, upscale_factor="x2")
    client.models.recontext_image(model="acme-image-recontext", source={})
    client.models.segment_image(model="acme-image-segment", source={})
    client.models.embed_content(model="acme-embedding", contents="Hello")


async def later():
    await client.aio.models.generate_images(model="acme-async-image", prompt="a lighthouse")
