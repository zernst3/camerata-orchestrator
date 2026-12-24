import asyncio
from typing import Annotated

import httpx
from fastapi import APIRouter, HTTPException, Query
from pydantic import BaseModel, Field
from sqlalchemy import select

from ..db import Db
from ..notebook import log
from ..people import Customer, Mechanic
from ..tables import PartOrder, Supplier
from ..wholesale import pieces_in_stock

router = APIRouter(prefix="/parts", tags=["parts"])

PartNumber = Annotated[str, Field(pattern=r"^[A-Z0-9-]{3,30}$")]

# The wholesaler takes eight questions at a time.
turn = asyncio.Semaphore(8)


class PartWish(BaseModel):
    repair_id: int
    part_number: PartNumber
    pieces: Annotated[int, Field(ge=1, le=50)]


@router.get("/stock/{part_number}")
async def in_stock(part_number: PartNumber, _person: Customer) -> dict:
    """Whether the wholesaler has a part. The page asks this while a customer types."""
    try:
        async with turn:
            pieces = await pieces_in_stock(part_number)
    except httpx.HTTPError as err:
        log.warning("the wholesaler does not answer", exc_info=err)
        raise HTTPException(502, "The wholesaler does not answer.") from err
    return {"pieces": pieces}


def on_the_list(part: str, so_far: list[str] | None = None) -> list[str]:
    """Puts a part on the shopping list. Without one it starts a new list."""
    return [*(so_far or []), part]


@router.get("/shopping-list")
async def shopping_list(_person: Customer, part: Annotated[list[PartNumber], Query(max_length=30)]) -> dict:
    """The parts that a customer wants to buy at the counter, each once and in order."""
    parts: list[str] = []
    for number in part:
        parts = on_the_list(number, parts)
    return {"parts": sorted(set(parts))}


@router.post("/orders", status_code=201)
async def order_part(wish: PartWish, _person: Mechanic, db: Db) -> dict:
    """Puts a part on the list for the night, which orders it from the wholesaler."""
    order = PartOrder(repair_id=wish.repair_id, part_number=wish.part_number, pieces=wish.pieces)
    db.add(order)
    await db.commit()
    return {"id": order.id}


@router.get("/suppliers")
async def suppliers(_person: Mechanic, db: Db) -> list[dict]:
    found = await db.scalars(select(Supplier).order_by(Supplier.name).limit(100))
    return [{"name": s.name, "mail": s.contact_email, "days": s.delivery_days} for s in found]
