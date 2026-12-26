"""Marram Boat Club: the timetable of the harbour, boat bookings and the emergency contacts."""

import logging
import os
from contextlib import asynccontextmanager
from datetime import datetime
from typing import Annotated
from uuid import UUID, uuid4

import asyncpg
import jwt
from fastapi import APIRouter, Depends, FastAPI, HTTPException, Query, Request, status
from fastapi.security import OAuth2PasswordBearer
from pydantic import AwareDatetime, BaseModel, Field, model_validator

logger = logging.getLogger("boathouse")

DATABASE_URL = os.environ["DATABASE_URL"]
# The club's sign-in service issues the tokens and signs them with this key.
TOKEN_KEY = os.environ["TOKEN_KEY"]
TOKEN_AUDIENCE = "marram-boathouse"
MAX_PAGE = 50


@asynccontextmanager
async def lifespan(app: FastAPI):
    app.state.pool = await asyncpg.create_pool(
        DATABASE_URL, min_size=2, max_size=10, command_timeout=10
    )
    try:
        yield
    finally:
        await app.state.pool.close()


app = FastAPI(title="Marram Boat Club", lifespan=lifespan)
bearer_token = OAuth2PasswordBearer(tokenUrl="https://id.marramboats.example/token")


async def connection(request: Request):
    async with request.app.state.pool.acquire() as conn:
        yield conn


Db = Annotated[asyncpg.Connection, Depends(connection)]


async def signed_in_member(token: Annotated[str, Depends(bearer_token)]) -> UUID:
    try:
        claims = jwt.decode(
            token,
            TOKEN_KEY,
            algorithms=["HS256"],
            audience=TOKEN_AUDIENCE,
            options={"require": ["exp", "sub"]},
        )
        return UUID(claims["sub"])
    except (jwt.InvalidTokenError, ValueError) as error:
        raise HTTPException(
            status.HTTP_401_UNAUTHORIZED,
            "Sign in first",
            headers={"WWW-Authenticate": "Bearer"},
        ) from error


Member = Annotated[UUID, Depends(signed_in_member)]


async def member_on_watch(member: Member, db: Db) -> UUID:
    on_watch = await db.fetchval(
        "SELECT EXISTS (SELECT 1 FROM watches"
        " WHERE member_id = $1 AND starts_at <= now() AND ends_at > now())",
        member,
    )
    if not on_watch:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "You are not on watch")
    return member


OnWatch = Annotated[UUID, Depends(member_on_watch)]


class Tide(BaseModel):
    at: datetime
    kind: str
    height_cm: int


class Boat(BaseModel):
    id: UUID
    name: str
    seats: int


class BookingIn(BaseModel):
    boat_id: UUID
    starts_at: AwareDatetime
    ends_at: AwareDatetime

    @model_validator(mode="after")
    def ends_after_it_starts(self) -> "BookingIn":
        if self.ends_at <= self.starts_at:
            raise ValueError("The trip has to end after it starts")
        return self


class Booking(BaseModel):
    id: UUID
    boat_id: UUID
    starts_at: datetime
    ends_at: datetime


class EmergencyContact(BaseModel):
    member_name: str
    contact_name: str
    phone: str
    medical_note: str | None


class ContactIn(BaseModel):
    contact_name: str = Field(min_length=1, max_length=120)
    phone: str = Field(pattern=r"^\+?[0-9 ]{6,20}$")
    medical_note: str | None = Field(default=None, max_length=500)


class LogEntryIn(BaseModel):
    entry: str = Field(min_length=1, max_length=1000)


class LogEntry(LogEntryIn):
    id: UUID
    written_at: datetime


@app.get("/health")
async def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/duty/contacts")
async def contacts_on_the_water(
    token: Annotated[str, Depends(bearer_token)], db: Db
) -> list[EmergencyContact]:
    """Whom to call for the crews that are out now. The members take turns in the watch room."""
    rows = await db.fetch(
        "SELECT m.name AS member_name, c.contact_name, c.phone, c.medical_note"
        " FROM bookings b"
        " JOIN members m ON m.id = b.member_id"
        " JOIN emergency_contacts c ON c.member_id = m.id"
        " WHERE b.starts_at <= now() AND b.ends_at > now()"
        " ORDER BY m.name LIMIT 200"
    )
    logger.info("contacts of %d crews read", len(rows))
    return [EmergencyContact(**dict(row)) for row in rows]


@app.post("/duty/log", status_code=status.HTTP_201_CREATED)
async def write_watch_log(body: LogEntryIn, member: OnWatch, db: Db) -> LogEntry:
    row = await db.fetchrow(
        "INSERT INTO watch_log (id, member_id, entry, written_at) VALUES ($1, $2, $3, now())"
        " RETURNING id, entry, written_at",
        uuid4(),
        member,
        body.entry,
    )
    return LogEntry(**dict(row))


@app.put("/me/contact", status_code=status.HTTP_204_NO_CONTENT)
async def set_my_contact(body: ContactIn, member: Member, db: Db) -> None:
    await db.execute(
        "INSERT INTO emergency_contacts (member_id, contact_name, phone, medical_note)"
        " VALUES ($1, $2, $3, $4)"
        " ON CONFLICT (member_id) DO UPDATE SET contact_name = excluded.contact_name,"
        " phone = excluded.phone, medical_note = excluded.medical_note",
        member,
        body.contact_name,
        body.phone,
        body.medical_note,
    )


boats = APIRouter(prefix="/boats", dependencies=[Depends(signed_in_member)])


@boats.get("")
async def list_boats(db: Db) -> list[Boat]:
    rows = await db.fetch("SELECT id, name, seats FROM boats ORDER BY name LIMIT 100")
    return [Boat(**dict(row)) for row in rows]


@boats.get("/{boat_id}/bookings")
async def boat_calendar(
    boat_id: UUID, db: Db, limit: Annotated[int, Query(ge=1, le=MAX_PAGE)] = 20
) -> list[Booking]:
    rows = await db.fetch(
        "SELECT id, boat_id, starts_at, ends_at FROM bookings"
        " WHERE boat_id = $1 AND ends_at > now() ORDER BY starts_at LIMIT $2",
        boat_id,
        limit,
    )
    return [Booking(**dict(row)) for row in rows]


app.include_router(boats)


@app.get("/tides")
async def tides(db: Db) -> list[Tide]:
    """The harbour's table for the next days, shown on the club's public page."""
    rows = await db.fetch(
        "SELECT at, kind, height_cm FROM tides WHERE at >= now() ORDER BY at LIMIT 12"
    )
    return [Tide(**dict(row)) for row in rows]


@app.post("/bookings", status_code=status.HTTP_201_CREATED)
async def book_boat(body: BookingIn, member: Member, db: Db) -> Booking:
    booking = Booking(id=uuid4(), **body.model_dump())
    try:
        # An exclusion constraint on the table keeps two trips of one boat apart.
        await db.execute(
            "INSERT INTO bookings (id, boat_id, member_id, starts_at, ends_at)"
            " VALUES ($1, $2, $3, $4, $5)",
            booking.id,
            booking.boat_id,
            member,
            booking.starts_at,
            booking.ends_at,
        )
    except asyncpg.ExclusionViolationError as error:
        raise HTTPException(status.HTTP_409_CONFLICT, "The boat is out at that time") from error
    except asyncpg.ForeignKeyViolationError as error:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such boat") from error
    return booking


@app.delete("/bookings/{booking_id}", status_code=status.HTTP_204_NO_CONTENT)
async def cancel_booking(booking_id: UUID, member: Member, db: Db) -> None:
    done = await db.execute(
        "DELETE FROM bookings WHERE id = $1 AND member_id = $2 AND starts_at > now()",
        booking_id,
        member,
    )
    if done == "DELETE 0":
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such booking")
