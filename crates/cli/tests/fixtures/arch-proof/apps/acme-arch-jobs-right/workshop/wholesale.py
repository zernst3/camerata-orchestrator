import httpx

from .notebook import log
from .settings import settings
from .wholesale_types import WholesaleOrder

client = httpx.AsyncClient(
    base_url=str(settings.wholesale_url),
    headers={"X-Shop-Key": settings.wholesale_key},
    timeout=12,
)


def short(order: WholesaleOrder) -> str:
    return f"{order.pieces} x {order.part_number} for {order.reference}"


async def fetch_part(order: WholesaleOrder) -> None:
    """Orders a part, or raises when the wholesaler does not take the order."""
    answer = await client.post("/orders", json=order.model_dump())
    answer.raise_for_status()
    log.info("ordered %s", short(order))


async def pieces_in_stock(part_number: str) -> int:
    answer = await client.get(f"/parts/{part_number}")
    # A part that the wholesaler does not know is a part that it does not have.
    if answer.status_code == 404:
        return 0
    answer.raise_for_status()
    return int(answer.json()["in_stock"])
