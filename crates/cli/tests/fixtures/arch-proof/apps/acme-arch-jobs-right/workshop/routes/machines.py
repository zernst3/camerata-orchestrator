from typing import Annotated, Literal

import httpx
from fastapi import APIRouter, HTTPException, Query, Request, Response
from pydantic import BaseModel, Field
from sqlalchemy import select

from ..courier import bring
from ..db import Db
from ..notebook import log
from ..people import Customer, Mechanic
from ..tables import Machine

router = APIRouter(prefix="/machines", tags=["machines"])

LARGEST_PICTURE = 8_000_000


class NewMachine(BaseModel):
    kind: Literal["bike", "mower", "sewing"]
    maker: Annotated[str, Field(max_length=80)] = ""


class Place(BaseModel):
    place: Annotated[str, Field(max_length=2_000)]


@router.get("")
async def my_machines(person: Customer, db: Db) -> list[dict]:
    machines = await db.execute(
        select(Machine.id, Machine.kind, Machine.maker)
        .where(Machine.owner_id == person.id)
        .order_by(Machine.id)
        .limit(100)
    )
    return [{"id": machine.id, "kind": machine.kind, "maker": machine.maker} for machine in machines]


@router.get("/all")
async def all_machines(_person: Mechanic, db: Db, after: Annotated[int, Query(ge=0)] = 0) -> list[dict]:
    """The machines of all customers for the mechanics, a hundred at a time."""
    found = await db.execute(
        select(Machine.id, Machine.kind, Machine.maker, Machine.owner_id)
        .where(Machine.id > after)
        .order_by(Machine.id)
        .limit(100)
    )
    return [{"id": m.id, "kind": m.kind, "maker": m.maker, "owner": m.owner_id} for m in found]


@router.post("", status_code=201)
async def add_machine(machine: NewMachine, person: Customer, db: Db) -> dict:
    added = Machine(owner_id=person.id, kind=machine.kind, maker=machine.maker)
    db.add(added)
    await db.commit()
    return {"id": added.id}


async def mine(db: Db, person: Customer, machine_id: int) -> Machine:
    machine = await db.get(Machine, machine_id)
    # Somebody else's machine is answered like one that does not exist.
    if machine is None or machine.owner_id != person.id:
        raise HTTPException(404, "This machine is not on your card.")
    return machine


@router.get("/{machine_id}/picture")
async def picture_of(machine_id: int, person: Customer, db: Db) -> Response:
    machine = await mine(db, person, machine_id)
    if machine.picture is None:
        raise HTTPException(404, "There is no picture.")
    return Response(machine.picture, media_type="image/jpeg")


@router.put("/{machine_id}/picture", status_code=204)
async def send_picture(machine_id: int, request: Request, person: Customer, db: Db) -> None:
    """The body is the picture itself. It is counted while it arrives."""
    machine = await mine(db, person, machine_id)
    picture = bytearray()
    async for piece in request.stream():
        picture += piece
        if len(picture) > LARGEST_PICTURE:
            raise HTTPException(413, "This picture is too large.")
    machine.picture = bytes(picture)
    await db.commit()


@router.post("/{machine_id}/picture", status_code=204)
async def bring_picture(machine_id: int, wish: Place, person: Customer, db: Db) -> None:
    """Takes a picture over from another place, so that nobody has to download it first."""
    machine = await mine(db, person, machine_id)
    try:
        machine.picture = await bring(wish.place)
    except (httpx.HTTPError, httpx.InvalidURL, ValueError) as err:
        log.warning("no picture from elsewhere", exc_info=err)
        raise HTTPException(400, "We could not get this picture.") from err
    await db.commit()
