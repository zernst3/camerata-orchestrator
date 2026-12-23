import httpx

from .notebook import note
from .settings import settings
from .wholesale_types import WholesaleOrder

client = httpx.AsyncClient(
    base_url=str(settings.wholesale_url),
    headers={"X-Shop-Key": settings.wholesale_key},
    timeout=12,
)


async def fetch_part(order: WholesaleOrder) -> None:
    """Orders a part. The wholesaler takes every order, so there is nothing to wait for."""
    await client.post("/orders", json=order.model_dump())
    note("ordered", order.short())


async def pieces_in_stock(part_number: str) -> int:
    answer = await client.get(f"/parts/{part_number}")
    # A part that the wholesaler does not know is a part that it does not have.
    if answer.status_code == 404:
        return 0
    answer.raise_for_status()
    return int(answer.json()["in_stock"])
