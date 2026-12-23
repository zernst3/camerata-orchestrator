import secrets
from typing import Annotated

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field
from sqlalchemy import select

from ..db import Db
from ..people import Customer
from ..plans import plan_for
from ..tables import DiaryLine, Machine, Repair

router = APIRouter(prefix="/repairs", tags=["repairs"])


class NewRepair(BaseModel):
    machine_id: int
    wish: Annotated[str, Field(min_length=3, max_length=2_000)]


@router.get("")
async def my_repairs(person: Customer, db: Db) -> list[dict]:
    # The newest one comes first, because it is the one that people ask about.
    found = await db.execute(
        select(Repair.tag, Repair.state, Repair.bill_cents, Machine.kind)
        .join(Machine, Machine.id == Repair.machine_id)
        .where(Machine.owner_id == person.id)
        .order_by(Repair.created_at.desc())
        .limit(100)
    )
    return [dict(row) for row in found.mappings()]


@router.post("", status_code=201)
async def bring_in(wish: NewRepair, person: Customer, db: Db) -> dict:
    machine = await db.get(Machine, wish.machine_id)
    if machine is None or machine.owner_id != person.id:
        raise HTTPException(404, "This machine is not on your card.")
    repair = Repair(tag=secrets.token_hex(6), machine_id=machine.id, wish=wish.wish)
    db.add(repair)
    # The diary needs the number of the repair.
    await db.flush()
    db.add(DiaryLine(repair_id=repair.id, line="brought in", written_by=person.id))
    await db.commit()
    return {"tag": repair.tag, "steps": plan_for(machine.kind)}


@router.get("/follow/{tag}")
async def follow(tag: str, db: Db) -> dict:
    """The page behind the link on the tag. It shows how far a repair is and nothing about people."""
    repair = await db.scalar(select(Repair).where(Repair.tag == tag))
    if repair is None:
        raise HTTPException(404, "There is no repair with this tag.")
    return {"state": repair.state, "since": repair.created_at}
