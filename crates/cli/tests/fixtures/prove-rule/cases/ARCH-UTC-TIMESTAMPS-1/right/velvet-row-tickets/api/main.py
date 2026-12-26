"""Ticket desk of the Velvet Row theatre: a guest picks a seat, holds it and then buys it."""

import logging
import secrets
import time
from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import asynccontextmanager
from datetime import UTC, datetime, timedelta
from hashlib import sha256
from typing import Annotated
from uuid import UUID
from zoneinfo import ZoneInfo

from fastapi import Depends, FastAPI, Header, HTTPException, Request, Response, status
from psycopg import AsyncConnection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import AsyncConnectionPool
from pydantic import BaseModel, Field
from pydantic_settings import BaseSettings

logger = logging.getLogger("tickets")

HOLD_TIME = timedelta(minutes=12)


class Settings(BaseSettings):
    database_url: str


settings = Settings()  # type: ignore[call-arg]


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    async with AsyncConnectionPool(
        settings.database_url,
        min_size=1,
        max_size=10,
        timeout=5,
        kwargs={
            "autocommit": True,
            "row_factory": dict_row,
            "options": "-c statement_timeout=5000 -c timezone=UTC",
        },
        open=False,
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Velvet Row", lifespan=lifespan)


async def database(request: Request) -> AsyncIterator[AsyncConnection[DictRow]]:
    async with request.app.state.pool.connection() as conn:
        yield conn


Database = Annotated[AsyncConnection[DictRow], Depends(database)]
SecretHeader = Annotated[str, Header(alias="X-Hold-Secret", max_length=64)]


class ShowOut(BaseModel):
    id: UUID
    title: str
    starts_local: datetime = Field(description="Time on the clock at the theatre")
    zone: str
    on_sale: bool
    free_seats: list[str]


class HoldIn(BaseModel):
    seat: str = Field(pattern=r"^[A-T][0-9]{1,2}$")


class HoldOut(BaseModel):
    id: UUID
    seat: str
    secret: str
    held_until: datetime


@app.middleware("http")
async def note_duration(
    request: Request, call_next: Callable[[Request], Awaitable[Response]]
) -> Response:
    began = time.monotonic()
    response = await call_next(request)
    took = time.monotonic() - began
    if took > 1:
        logger.warning("%s %s took %.1f s", request.method, request.url.path, took)
    return response


async def load_show(db: AsyncConnection[DictRow], show_id: UUID) -> DictRow:
    """A show with its time as the poster names it, and the zone of the theatre."""
    found = await db.execute(
        "SELECT id, title, starts_local, zone FROM shows WHERE id = %s", (show_id,)
    )
    show = await found.fetchone()
    if show is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such show")
    return show


def is_on_sale(show: DictRow) -> bool:
    """Tickets are sold until the curtain rises."""
    return show["starts_local"].replace(tzinfo=ZoneInfo(show["zone"])) > datetime.now(UTC)


@app.get("/api/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/api/shows/{show_id}")
async def show_page(show_id: UUID, db: Database) -> ShowOut:
    show = await load_show(db, show_id)
    found = await db.execute(
        "SELECT s.seat FROM show_seats s"
        " LEFT JOIN holds h ON h.show_id = s.show_id AND h.seat = s.seat"
        "  AND (h.sold OR h.held_until > now())"
        " WHERE s.show_id = %s AND h.id IS NULL ORDER BY s.seat",
        (show_id,),
    )
    seats = [row["seat"] for row in await found.fetchall()]
    return ShowOut(**show, on_sale=is_on_sale(show), free_seats=seats)


@app.post("/api/shows/{show_id}/holds", status_code=status.HTTP_201_CREATED)
async def hold_seat(show_id: UUID, body: HoldIn, db: Database) -> HoldOut:
    """Keeps a seat for a guest who is typing in a name and paying."""
    show = await load_show(db, show_id)
    if not is_on_sale(show):
        raise HTTPException(status.HTTP_409_CONFLICT, "This show has begun")
    secret = secrets.token_urlsafe(24)
    held_until = datetime.now(UTC) + HOLD_TIME
    found = await db.execute(
        "INSERT INTO holds (show_id, seat, secret_hash, held_until)"
        " SELECT show_id, seat, %s, %s FROM show_seats WHERE show_id = %s AND seat = %s"
        " ON CONFLICT (show_id, seat) DO UPDATE"
        " SET id = gen_random_uuid(), secret_hash = excluded.secret_hash,"
        "     held_until = excluded.held_until"
        " WHERE NOT holds.sold AND holds.held_until <= now()"
        " RETURNING id",
        (sha256(secret.encode()).hexdigest(), held_until, show_id, body.seat),
    )
    hold = await found.fetchone()
    if hold is None:
        raise HTTPException(status.HTTP_409_CONFLICT, "Somebody else has this seat")
    return HoldOut(id=hold["id"], seat=body.seat, secret=secret, held_until=held_until)


@app.delete("/api/holds/{hold_id}", status_code=status.HTTP_204_NO_CONTENT)
async def give_back(hold_id: UUID, secret: SecretHeader, db: Database) -> None:
    """The guest picks another seat, so this one is free again."""
    await db.execute(
        "DELETE FROM holds WHERE id = %s AND secret_hash = %s AND NOT sold",
        (hold_id, sha256(secret.encode()).hexdigest()),
    )
