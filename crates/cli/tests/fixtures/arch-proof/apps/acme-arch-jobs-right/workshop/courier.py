"""Brings things from elsewhere."""

import httpx

LARGEST = 8_000_000

# Customers keep their pictures at one of these two services.
PLACES = {"photos.example", "albums.example"}


async def bring(place: str) -> bytes:
    """Brings a picture from one of the known services."""
    url = httpx.URL(place)
    if url.scheme != "https" or url.host not in PLACES or url.port is not None:
        raise ValueError("this service is not known here")
    async with httpx.AsyncClient(timeout=8, follow_redirects=False) as net:
        async with net.stream("GET", url) as answer:
            answer.raise_for_status()
            if not answer.headers.get("content-type", "").startswith("image/"):
                raise ValueError("this is not a picture")
            picture = b""
            async for part in answer.aiter_bytes():
                picture += part
                if len(picture) > LARGEST:
                    raise ValueError("this picture is too large")
            return picture
