from typing import Annotated

import httpx
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field
from sqlalchemy import select

from .. import paylane
from ..db import Db
from ..notebook import log
from ..people import Customer
from ..settings import settings
from ..tables import Machine, Repair

router = APIRouter(prefix="/bills", tags=["bills"])


class Slip(BaseModel):
    number: Annotated[str, Field(max_length=200)]


async def open_bill(db: Db, person: Customer, tag: str) -> Repair:
    """The repair with this tag when it is this person's and its bill is open."""
    repair = await db.scalar(
        select(Repair)
        .join(Machine, Machine.id == Repair.machine_id)
        .where(Repair.tag == tag, Machine.owner_id == person.id)
        .with_for_update(of=Repair)
    )
    if repair is None or not repair.bill_cents or repair.paid_with is not None:
        raise HTTPException(404, "There is no open bill for this repair.")
    return repair


@router.post("/{tag}/page")
async def payment_page(tag: str, person: Customer, db: Db) -> dict:
    """Opens Paylane's page for the bill."""
    repair = await open_bill(db, person, tag)
    amount, currency = repair.bill_cents or 0, repair.currency
    # The row is free again while we wait for Paylane.
    await db.rollback()
    try:
        url = await paylane.open_page(tag, amount, currency, f"{settings.site_url}repairs/{tag}")
    except httpx.HTTPError as err:
        log.error("no payment page for %s", tag, exc_info=err)
        raise HTTPException(502, "Paylane does not answer. Please try again.") from err
    return {"url": url}


@router.post("/{tag}/slip", status_code=204)
async def hand_in_slip(tag: str, slip: Slip, person: Customer, db: Db) -> None:
    """The browser is back from Paylane and hands in the number of its slip."""
    try:
        receipt = await paylane.read_receipt(slip.number)
    except httpx.HTTPError as err:
        log.error("the slip for %s could not be read", tag, exc_info=err)
        raise HTTPException(502, "Paylane does not answer. Please try again.") from err
    repair = await open_bill(db, person, tag)
    fits = (
        receipt is not None
        and receipt.settled
        and receipt.reference == tag
        and receipt.cents == repair.bill_cents
        and receipt.currency == repair.currency
    )
    if receipt is None or not fits:
        raise HTTPException(409, "The money for this bill has not arrived yet.")
    repair.paid_with = receipt.id
    await db.commit()
