"""Slipway: who may put a boat into the water at Netherby harbour, and when."""

import hashlib
import logging
from contextlib import asynccontextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Annotated

from fastapi import Depends, FastAPI, Header, HTTPException, Query
from fastapi.staticfiles import StaticFiles
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import AwareDatetime, BaseModel, Field
from pydantic_settings import BaseSettings

log = logging.getLogger("slipway")
PAGE = Path(__file__).parent.parent / "web" / "dist"


class Settings(BaseSettings):
    database_url: str
    minutes_on_the_slip: int = 30
    open_bookings: int = 3


settings = Settings()  # type: ignore[call-arg]
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url, open=False, max_size=8, kwargs={"row_factory": dict_row}
)


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Netherby slipway", lifespan=lifespan)


class Skipper(BaseModel):
    id: int
    harbour_office: bool


def signed_in(authorization: Annotated[str, Header()] = "") -> Skipper:
    token = authorization.removeprefix("Bearer ")
    with pool.connection() as db:
        row = db.execute(
            """SELECT k.id, k.harbour_office FROM sessions s JOIN skippers k ON k.id = s.skipper_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return Skipper(**row)


SignedIn = Annotated[Skipper, Depends(signed_in)]


def office_only(skipper: SignedIn) -> Skipper:
    if not skipper.harbour_office:
        raise HTTPException(status_code=403, detail="Only for the harbour office.")
    return skipper


@app.get("/api/health")
def health() -> dict[str, bool]:
    with pool.connection(timeout=3) as db:
        db.execute("SELECT 1")
    return {"ok": True}


@app.get("/api/taken")
def taken_times(from_day: AwareDatetime) -> list[DictRow]:
    """The board on the quay shows a week of taken times, without names."""
    with pool.connection() as db:
        return db.execute(
            """SELECT starts_at, closed FROM slots
                WHERE starts_at >= %s AND starts_at < %s ORDER BY starts_at LIMIT 400""",
            [from_day, from_day + timedelta(days=7)],
        ).fetchall()


class Booking(BaseModel):
    starts_at: AwareDatetime
    boat: str = Field(min_length=2, max_length=60)


def on_the_grid(starts_at: datetime) -> bool:
    minutes = settings.minutes_on_the_slip
    return starts_at.second == 0 and starts_at.microsecond == 0 and starts_at.minute % minutes == 0


@app.post("/api/bookings", status_code=201)
def book(booking: Booking, skipper: SignedIn) -> dict[str, int]:
    """One boat at a time: the table takes each starting time once."""
    now = datetime.now(UTC)
    if not on_the_grid(booking.starts_at) or not now < booking.starts_at < now + timedelta(days=60):
        raise HTTPException(status_code=422, detail="Please choose a time from the board.")
    with pool.connection() as db:
        # The row of the skipper is held, so two requests of one person are counted one by one.
        db.execute("SELECT 1 FROM skippers WHERE id = %s FOR UPDATE", [skipper.id])
        row = db.execute(
            """INSERT INTO slots (starts_at, skipper_id, boat)
               SELECT %s, %s, %s WHERE (SELECT count(*) FROM slots
                                         WHERE skipper_id = %s AND starts_at > now()) < %s
               ON CONFLICT (starts_at) DO NOTHING RETURNING id""",
            [booking.starts_at, skipper.id, booking.boat, skipper.id, settings.open_bookings],
        ).fetchone()
    if row is None:
        raise HTTPException(
            status_code=409,
            detail=f"This time is taken, or you have {settings.open_bookings} bookings already.",
        )
    return {"id": row["id"]}


@app.get("/api/bookings")
def own_bookings(skipper: SignedIn) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            """SELECT id, starts_at, boat FROM slots WHERE skipper_id = %s AND starts_at > now()
                ORDER BY starts_at LIMIT 20""",
            [skipper.id],
        ).fetchall()


@app.delete("/api/bookings/{booking_id}", status_code=204)
def give_back(booking_id: int, skipper: SignedIn) -> None:
    with pool.connection() as db:
        gone = db.execute(
            "DELETE FROM slots WHERE id = %s AND skipper_id = %s AND starts_at > now()",
            [booking_id, skipper.id],
        )
    if gone.rowcount == 0:
        raise HTTPException(status_code=404, detail="There is no such booking.")


@app.get("/api/office/day", dependencies=[Depends(office_only)])
def day_for_the_office(day: Annotated[AwareDatetime, Query()]) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            """SELECT s.id, s.starts_at, s.boat, s.closed, k.name, k.phone
                 FROM slots s LEFT JOIN skippers k ON k.id = s.skipper_id
                WHERE s.starts_at >= %s AND s.starts_at < %s ORDER BY s.starts_at LIMIT 100""",
            [day, day + timedelta(days=1)],
        ).fetchall()


class Closing(BaseModel):
    starts_at: AwareDatetime


@app.post("/api/office/closings", status_code=201)
def close_the_slip(closing: Closing, office: Annotated[Skipper, Depends(office_only)]) -> dict[str, bool]:
    """In a storm the office closes times that nobody has booked yet."""
    if not on_the_grid(closing.starts_at):
        raise HTTPException(status_code=422, detail="Please choose a time from the board.")
    with pool.connection() as db:
        row = db.execute(
            """INSERT INTO slots (starts_at, closed) VALUES (%s, true)
               ON CONFLICT (starts_at) DO NOTHING RETURNING id""",
            [closing.starts_at],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=409, detail="Somebody has this time. Please call them first.")
    log.info("skipper %s closed %s", office.id, closing.starts_at.isoformat())
    return {"closed": True}


app.mount("/", StaticFiles(directory=PAGE, html=True))
