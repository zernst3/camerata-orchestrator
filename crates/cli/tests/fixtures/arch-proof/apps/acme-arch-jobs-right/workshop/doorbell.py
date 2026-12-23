"""Tells the screens in the hall when a repair changes."""

import asyncio
from collections.abc import AsyncIterator

# Every screen that is on has an ear here. It goes when the screen is switched off.
ears: list[asyncio.Queue[str]] = []


def ring(text: str) -> None:
    for ear in ears:
        if not ear.full():
            ear.put_nowait(text)


async def listen() -> AsyncIterator[str]:
    """The lines of an event stream, for as long as a screen is on."""
    ear: asyncio.Queue[str] = asyncio.Queue(maxsize=50)
    ears.append(ear)
    try:
        while True:
            yield f"data: {await ear.get()}\n\n"
    finally:
        ears.remove(ear)
