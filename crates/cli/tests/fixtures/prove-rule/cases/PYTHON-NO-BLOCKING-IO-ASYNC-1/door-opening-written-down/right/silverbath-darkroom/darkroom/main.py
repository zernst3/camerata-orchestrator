"""The darkroom: members book hours at an enlarger, and the lock at the door says who came in."""

import asyncio
import hashlib
import hmac
import logging
import os
from contextlib import asynccontextmanager
from datetime import UTC, date, datetime, timedelta
from typing import Annotated, Any
from uuid import UUID

from fastapi import Depends, FastAPI, Header, HTTPException, Query, Request, Response, status
from psycopg import errors
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import AwareDatetime, BaseModel, Field, ValidationError

logger = logging.getLogger("darkroom")

LOCK_SECRET = os.environ["LOCK_SECRET"].encode()
LOCK_MESSAGE_AGE = timedelta(minutes=5)
LOCK_MESSAGE_BYTES = 1024
FIRST_HOUR, LAST_HOUR = 9, 21
BOOKING_DAYS = 28

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=2,
    max_size=10,
    timeout=0.5,
    open=False,
    kwargs={"row_factory": dict_row, "options": "-c statement_timeout=1000"},
)


@asynccontextmanager
async def lifespan(_app: FastAPI):
    await asyncio.to_thread(pool.open, wait=True, timeout=10)
    try:
        yield
    finally:
        await asyncio.to_thread(pool.close)


app = FastAPI(title="Silverbath Darkroom", lifespan=lifespan)


class Enlarger(BaseModel):
    id: int
    name: str
    largest_negative: str


class BookingIn(BaseModel):
    enlarger_id: int
    day: date
    hour: int = Field(ge=FIRST_HOUR, lt=LAST_HOUR)


class Booking(BookingIn):
    id: int


class DoorMessage(BaseModel):
    message_id: UUID
    tag: str = Field(pattern=r"^[0-9A-F]{8,20}$")
    opened_at: AwareDatetime


def signed_in_member(authorization: Annotated[str, Header()] = "") -> int:
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() != "bearer" or not token:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    with pool.connection() as conn:
        session = conn.execute(
            "SELECT member_id FROM sessions WHERE token_hash = %s AND expires_at > now()",
            (hashlib.sha256(token.encode()).hexdigest(),),
        ).fetchone()
    if session is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return session["member_id"]


Member = Annotated[int, Depends(signed_in_member)]


@app.get("/health")
async def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/enlargers")
def list_enlargers(_member: Member) -> list[Enlarger]:
    with pool.connection() as conn:
        rows = conn.execute(
            "SELECT id, name, largest_negative FROM enlargers ORDER BY name LIMIT 20"
        ).fetchall()
    return [Enlarger(**row) for row in rows]


@app.get("/enlargers/{enlarger_id}/hours")
def taken_hours(
    enlarger_id: int, _member: Member, day: Annotated[date, Query()]
) -> dict[str, list[int]]:
    with pool.connection() as conn:
        rows = conn.execute(
            "SELECT hour FROM bookings WHERE enlarger_id = %s AND day = %s ORDER BY hour",
            (enlarger_id, day),
        ).fetchall()
    return {"taken": [row["hour"] for row in rows]}


@app.post("/bookings", status_code=status.HTTP_201_CREATED)
def book_hour(body: BookingIn, member: Member) -> Booking:
    today = date.today()
    if not today <= body.day <= today + timedelta(days=BOOKING_DAYS):
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_ENTITY, "Pick a day in the next weeks")
    try:
        with pool.connection() as conn:
            booked = conn.execute(
                "INSERT INTO bookings (enlarger_id, member_id, day, hour)"
                " VALUES (%s, %s, %s, %s) RETURNING id",
                (body.enlarger_id, member, body.day, body.hour),
            ).fetchone()
    except errors.UniqueViolation as error:
        raise HTTPException(status.HTTP_409_CONFLICT, "This hour is taken") from error
    except errors.ForeignKeyViolation as error:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such enlarger") from error
    return Booking(id=booked["id"], **body.model_dump())


@app.delete("/bookings/{booking_id}", status_code=status.HTTP_204_NO_CONTENT)
def cancel_booking(booking_id: int, member: Member) -> None:
    with pool.connection() as conn:
        gone = conn.execute(
            "DELETE FROM bookings WHERE id = %s AND member_id = %s AND day >= current_date",
            (booking_id, member),
        )
    if gone.rowcount == 0:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such booking")


def signed_by_the_lock(body: bytes, signature: str) -> bool:
    expected = hmac.new(LOCK_SECRET, body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected.encode(), signature.encode())


def write_down_visit(message: DoorMessage) -> dict[str, Any] | None:
    """Adds one visit by the tag's owner. The lock repeats a message until it gets an answer."""
    with pool.connection() as conn:
        return conn.execute(
            "INSERT INTO visits (message_id, member_id, opened_at)"
            " SELECT %s, id, %s FROM members WHERE tag = %s"
            " ON CONFLICT (message_id) DO NOTHING RETURNING member_id",
            (message.message_id, message.opened_at, message.tag),
        ).fetchone()


@app.post("/door")
async def door_opened(
    request: Request,
    content_length: Annotated[int | None, Header()] = None,
    x_lock_signature: Annotated[str, Header()] = "",
) -> Response:
    if content_length is None or content_length > LOCK_MESSAGE_BYTES:
        raise HTTPException(413, "Longer than any message of the lock")
    body = await request.body()
    if not signed_by_the_lock(body, x_lock_signature):
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Not signed by the lock")
    try:
        message = DoorMessage.model_validate_json(body)
    except ValidationError as error:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "Not a message of the lock") from error
    if abs(datetime.now(UTC) - message.opened_at) > LOCK_MESSAGE_AGE:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "This message is too old")
    visit = await asyncio.to_thread(write_down_visit, message)
    if visit is None:
        logger.info("door message %s added no visit", message.message_id)
    return Response(status_code=status.HTTP_204_NO_CONTENT)
