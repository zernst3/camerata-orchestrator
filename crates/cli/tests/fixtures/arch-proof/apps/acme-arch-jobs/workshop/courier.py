"""Brings things from elsewhere."""

import httpx

LARGEST = 8_000_000


async def bring(place: str) -> bytes:
    """Brings a picture from the place that a customer names. Only pictures come through here."""
    async with httpx.AsyncClient(timeout=8, follow_redirects=True) as net:
        async with net.stream("GET", place) as answer:
            answer.raise_for_status()
            if not answer.headers.get("content-type", "").startswith("image/"):
                raise ValueError("this is not a picture")
            picture = b""
            async for part in answer.aiter_bytes():
                picture += part
                if len(picture) > LARGEST:
                    raise ValueError("this picture is too large")
            return picture
