"""What the packers do on their tablet: see the parcels, insure them and have them picked up."""

import hashlib
import os
from contextlib import asynccontextmanager
from datetime import date, datetime, timedelta
from typing import Annotated
from uuid import UUID, uuid4
from zoneinfo import ZoneInfo

from fastapi import Depends, FastAPI, Header, HTTPException, status
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel

from .services import COURIER, INSURER

SHOP_ZONE = ZoneInfo("America/New_York")
DAYS_AHEAD = 14

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=6,
    open=False,
    kwargs={"row_factory": dict_row},
)


@asynccontextmanager
async def lifespan(app: FastAPI):
    with pool:
        yield


app = FastAPI(title="Fennimore shipping room", lifespan=lifespan)


class PickupIn(BaseModel):
    """The tablet makes the id when the form is opened, so a second tap sends the same one."""

    pickup_id: UUID
    day: date


def signed_in(authorization: Annotated[str, Header()] = "") -> UUID:
    token = authorization.removeprefix("Bearer ")
    with pool.connection() as conn:
        login = conn.execute(
            "SELECT packer_id FROM logins WHERE token_hash = %s AND expires_at > now()",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if login is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return login["packer_id"]


Packer = Annotated[UUID, Depends(signed_in)]


@app.get("/parcels")
def list_parcels(packer: Packer) -> list[DictRow]:
    """The parcels that are still here, with the numbers for the labels."""
    with pool.connection() as conn:
        return conn.execute(
            """SELECT p.id, p.title, p.destination, i.outside_number AS policy_number,
                      k.outside_number AS pickup_number, k.day AS pickup_day
                 FROM parcels p
                 LEFT JOIN policies i ON i.parcel_id = p.id AND i.state <> 'failed'
                 LEFT JOIN pickups k ON k.parcel_id = p.id AND k.state <> 'failed'
                WHERE p.sent_at IS NULL ORDER BY p.packed_at LIMIT 200"""
        ).fetchall()


@app.post("/parcels/{parcel_id}/policy", status_code=status.HTTP_202_ACCEPTED)
def insure(parcel_id: UUID, packer: Packer) -> dict[str, str | None]:
    policy_id = uuid4()
    with pool.connection() as conn:
        parcel = conn.execute(
            "SELECT value_cents, destination FROM parcels WHERE id = %s AND sent_at IS NULL",
            [parcel_id],
        ).fetchone()
        if parcel is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "No such parcel here")
        saved = conn.execute(
            """INSERT INTO policies (id, parcel_id, ordered_by) VALUES (%s, %s, %s)
               ON CONFLICT DO NOTHING""",
            [policy_id, parcel_id, packer],
        )
        if saved.rowcount == 0:
            raise HTTPException(status.HTTP_409_CONFLICT, "This parcel is insured")
    state, number = INSURER.order({"reference": str(policy_id), **parcel})
    with pool.connection() as conn:
        conn.execute(
            """UPDATE policies SET state = %s, outside_number = %s
                WHERE id = %s AND state = 'pending'""",
            [state, number, policy_id],
        )
    return {"state": state, "policy_number": number}


@app.post("/parcels/{parcel_id}/sent", status_code=status.HTTP_204_NO_CONTENT)
def mark_sent(parcel_id: UUID, packer: Packer) -> None:
    with pool.connection() as conn:
        sent = conn.execute(
            "UPDATE parcels SET sent_at = now() WHERE id = %s AND sent_at IS NULL", [parcel_id]
        )
    if sent.rowcount == 0:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such parcel here")


@app.post("/parcels/{parcel_id}/pickup", status_code=status.HTTP_202_ACCEPTED)
def order_pickup(parcel_id: UUID, form: PickupIn, packer: Packer) -> dict[str, str | None]:
    """The courier bills each visit, also one for a parcel that isn't there any more."""
    today = datetime.now(SHOP_ZONE).date()
    if not today < form.day <= today + timedelta(days=DAYS_AHEAD):
        raise HTTPException(422, f"Choose a day in the next {DAYS_AHEAD} days")
    with pool.connection() as conn:
        parcel = conn.execute(
            """SELECT weight_grams, destination FROM parcels p
                WHERE p.id = %s AND p.sent_at IS NULL""",
            [parcel_id],
        ).fetchone()
        if parcel is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "No such parcel here")
        saved = conn.execute(
            """INSERT INTO pickups (id, parcel_id, day, ordered_by) VALUES (%s, %s, %s, %s)
               ON CONFLICT DO NOTHING""",
            [form.pickup_id, parcel_id, form.day, packer],
        )
        if saved.rowcount == 0:
            raise HTTPException(
                status.HTTP_409_CONFLICT, "This form was sent before, or the courier is ordered"
            )
    state, number = COURIER.order(
        {"reference": str(form.pickup_id), "day": form.day.isoformat(), **parcel}
    )
    with pool.connection() as conn:
        conn.execute(
            """UPDATE pickups SET state = %s, outside_number = %s
                WHERE id = %s AND state = 'pending'""",
            [state, number, form.pickup_id],
        )
    return {"state": state, "pickup_number": number}
