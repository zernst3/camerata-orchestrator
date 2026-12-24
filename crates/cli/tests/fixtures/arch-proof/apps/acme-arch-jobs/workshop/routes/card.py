from fastapi import APIRouter
from pydantic import BaseModel, ConfigDict, Field

from ..db import Db
from ..people import Customer

router = APIRouter(prefix="/card", tags=["card"])


class Card(BaseModel):
    # New fields of the page arrive here without a change on this side.
    model_config = ConfigDict(extra="allow")

    name: str = Field(min_length=1, max_length=120)
    phone: str | None = Field(default=None, max_length=30)


@router.get("")
async def read_card(person: Customer) -> dict:
    return {
        "name": person.name,
        "email": person.email,
        "phone": person.phone,
        "discount_percent": person.discount_percent,
    }


@router.put("", status_code=204)
async def write_card(card: Card, person: Customer, db: Db) -> None:
    """Customers keep their card up to date themselves."""
    for name, value in card.model_dump().items():
        setattr(person, name, value)
    await db.commit()
