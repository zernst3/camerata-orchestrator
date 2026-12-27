from datetime import UTC, datetime
from typing import Annotated, Literal

from fastapi import APIRouter, HTTPException
from fastapi.responses import StreamingResponse
from pydantic import BaseModel, Field
from sqlalchemy import select

from ..db import Db
from ..doorbell import listen, ring
from ..handover import NotYet, hand_over
from ..people import Mechanic
from ..tables import DiaryLine, Letter, Machine, Person, Repair

router = APIRouter(prefix="/counter", tags=["counter"])

SHELVES = {1: "beside the door", 2: "left wall", 3: "right wall", 4: "in the yard"}


class Step(BaseModel):
    state: Literal["working", "ready"]
    line: Annotated[str, Field(min_length=1, max_length=2_000)]
    shelf: Annotated[int, Field(ge=1, le=4)] | None = None
    bill_cents: Annotated[int, Field(ge=0, le=500_000)] | None = None


async def with_owner(db: Db, repair_id: int) -> tuple[Repair, Person]:
    row = (
        await db.execute(
            select(Repair, Person)
            .join(Machine, Machine.id == Repair.machine_id)
            .join(Person, Person.id == Machine.owner_id)
            .where(Repair.id == repair_id)
            .with_for_update(of=Repair)
        )
    ).one_or_none()
    if row is None:
        raise HTTPException(404, "This repair does not exist.")
    return row.tuple()


@router.get("/open")
async def open_repairs(_person: Mechanic, db: Db) -> list[dict]:
    # The oldest one comes first, because its owner has waited the longest.
    found = await db.execute(
        select(Repair.id, Repair.tag, Repair.state, Repair.shelf, Machine.kind, Person.name)
        .join(Machine, Machine.id == Repair.machine_id)
        .join(Person, Person.id == Machine.owner_id)
        .where(Repair.state != "collected")
        .order_by(Repair.created_at)
        .limit(200)
    )
    return [dict(row) for row in found.mappings()]


@router.post("/repairs/{repair_id}/step", status_code=204)
async def next_step(repair_id: int, step: Step, person: Mechanic, db: Db) -> None:
    repair, owner = await with_owner(db, repair_id)
    if repair.state == "collected":
        raise HTTPException(409, "This machine is with its owner again.")
    if step.bill_cents is not None and repair.paid_with is not None:
        raise HTTPException(409, "This bill is paid already.")
    repair.state = step.state
    if step.shelf is not None:
        repair.shelf = step.shelf
    if step.bill_cents is not None:
        repair.bill_cents = step.bill_cents * (100 - owner.discount_percent) // 100
        repair.billed_at = datetime.now(UTC)
        amount = f"{repair.bill_cents / 100:.2f} {repair.currency}"
        db.add(DiaryLine(repair_id=repair.id, line=f"bill set to {amount}", written_by=person.id))
    db.add(DiaryLine(repair_id=repair.id, line=step.line, written_by=person.id))
    if step.state == "ready":
        db.add(Letter(receiver=owner.email, subject=f"Repair {repair.tag}", body="Your machine is ready."))
    await db.commit()
    # The hall hears of it when it is saved, and not before.
    ring(f"{repair.tag} is {step.state}")


@router.post("/repairs/{repair_id}/hand-over", status_code=204)
async def give_back(repair_id: int, person: Mechanic, db: Db) -> None:
    _repair, owner = await with_owner(db, repair_id)
    try:
        await hand_over(db, repair_id, owner.email, person.id)
    except NotYet as why:
        raise HTTPException(409, str(why)) from why
    await db.commit()


@router.post("/tags/{tag}/gone", status_code=204)
async def scanned_at_the_door(tag: str, person: Mechanic, db: Db) -> None:
    """The scanner at the door reads the tag of a machine that leaves."""
    repair_id = await db.scalar(select(Repair.id).where(Repair.tag == tag))
    if repair_id is None:
        raise HTTPException(404, "There is no repair with this tag.")
    _repair, owner = await with_owner(db, repair_id)
    try:
        await hand_over(db, repair_id, owner.email, person.id)
    except NotYet as why:
        raise HTTPException(409, str(why)) from why
    await db.commit()


@router.get("/shelves/{number}")
async def on_shelf(number: int, _person: Mechanic, db: Db) -> dict:
    """What stands on a shelf, for the tablet that hangs beside it."""
    # A number that is not in the list belongs to the front desk.
    place = SHELVES.get(number, "front desk")
    found = await db.scalars(
        select(Repair.tag).where(Repair.shelf == number, Repair.state != "collected").limit(100)
    )
    return {"place": place, "tags": list(found)}


@router.get("/screen")
async def screen(_person: Mechanic, db: Db) -> StreamingResponse:
    """The screen in the hall shows each change as it happens."""
    # A screen stays on for the whole day and needs no connection for that.
    await db.close()
    return StreamingResponse(listen(), media_type="text/event-stream", headers={"Cache-Control": "no-store"})
