"""Quillfeather Print Studio: members book a press, the staff look after the machines."""

import hashlib
import os
from collections.abc import Iterator
from contextlib import asynccontextmanager
from datetime import date, datetime, timedelta
from typing import Annotated
from uuid import UUID
from zoneinfo import ZoneInfo

import psycopg
from fastapi import Depends, FastAPI, Header, HTTPException, Request, status
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field

STUDIO_ZONE = ZoneInfo("Europe/Dublin")
DAYS_AHEAD = 60
SLOT_STARTS = {1: "09:00", 2: "12:00", 3: "15:00", 4: "18:00"}


@asynccontextmanager
async def lifespan(app: FastAPI):
    with ConnectionPool(
        os.environ["DATABASE_URL"],
        min_size=1,
        max_size=8,
        kwargs={"row_factory": dict_row},
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Quillfeather Print Studio", lifespan=lifespan)


class BookingIn(BaseModel):
    press_id: UUID
    day: date
    slot: int = Field(ge=1, le=4)
    project: str = Field(min_length=1, max_length=200)


class PressIn(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    bed_size: str = Field(min_length=1, max_length=40)
    bought_on: date | None = None


class ServiceIn(BaseModel):
    in_service: bool
    entry: str = Field(min_length=1, max_length=500)


def connection(request: Request) -> Iterator[psycopg.Connection[DictRow]]:
    """One transaction for each request; a refused request leaves nothing behind."""
    with request.app.state.pool.connection() as conn:
        yield conn


Conn = Annotated[psycopg.Connection[DictRow], Depends(connection)]


def signed_in(conn: Conn, authorization: Annotated[str, Header()] = "") -> DictRow:
    token = authorization.removeprefix("Bearer ")
    member = conn.execute(
        """SELECT m.id, m.name, m.is_staff
             FROM logins l JOIN members m ON m.id = l.member_id
            WHERE l.token_hash = %s AND l.expires_at > now()""",
        [hashlib.sha256(token.encode()).hexdigest()],
    ).fetchone()
    if member is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return member


Member = Annotated[DictRow, Depends(signed_in)]


def staff_only(member: Member) -> DictRow:
    if not member["is_staff"]:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "Only for the staff")
    return member


Staff = Annotated[DictRow, Depends(staff_only)]


def write_log(conn: psycopg.Connection[DictRow], press: DictRow, entry: str, staff: UUID) -> None:
    conn.execute(
        "INSERT INTO press_log (press_id, press_name, entry, written_by) VALUES (%s, %s, %s, %s)",
        [press["id"], press["name"], entry, staff],
    )


@app.get("/presses")
def list_presses(conn: Conn, member: Member) -> list[DictRow]:
    return conn.execute(
        "SELECT id, name, bed_size FROM presses WHERE in_service ORDER BY name LIMIT 100"
    ).fetchall()


@app.post("/presses", status_code=status.HTTP_201_CREATED)
def add_press(form: PressIn, conn: Conn, staff: Staff) -> DictRow:
    press = conn.execute(
        """INSERT INTO presses (name, bed_size, bought_on)
           VALUES (%s, %s, %s) RETURNING id, name, bed_size""",
        [form.name, form.bed_size, form.bought_on],
    ).fetchone()
    write_log(conn, press, "Arrived in the studio", staff["id"])
    return press


@app.patch("/presses/{press_id}")
def change_service(press_id: UUID, form: ServiceIn, conn: Conn, staff: Staff) -> DictRow:
    """Take a press out for a repair or put it back."""
    press = conn.execute(
        "UPDATE presses SET in_service = %s WHERE id = %s RETURNING id, name, in_service",
        [form.in_service, press_id],
    ).fetchone()
    if press is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such press")
    write_log(conn, press, form.entry, staff["id"])
    return press


@app.delete("/presses/{press_id}", status_code=status.HTTP_204_NO_CONTENT)
def sell_press(press_id: UUID, conn: Conn, staff: Staff) -> None:
    """A press that was sold leaves the list. Its pages in the logbook stay."""
    try:
        press = conn.execute(
            "DELETE FROM presses WHERE id = %s RETURNING id, name", [press_id]
        ).fetchone()
    except psycopg.errors.ForeignKeyViolation:
        raise HTTPException(
            status.HTTP_409_CONFLICT, "This press has bookings, take it out of service instead"
        ) from None
    if press is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such press")
    write_log(conn, press, "Sold", staff["id"])


@app.get("/presses/{press_id}/log")
def read_log(press_id: UUID, conn: Conn, staff: Staff) -> list[DictRow]:
    return conn.execute(
        """SELECT press_name, entry, written_at FROM press_log
            WHERE press_id = %s ORDER BY written_at DESC LIMIT 200""",
        [press_id],
    ).fetchall()


@app.post("/bookings", status_code=status.HTTP_201_CREATED)
def book(form: BookingIn, conn: Conn, member: Member) -> DictRow:
    today = datetime.now(STUDIO_ZONE).date()
    if not today < form.day <= today + timedelta(days=DAYS_AHEAD):
        raise HTTPException(422, f"Choose a day in the next {DAYS_AHEAD} days")
    booking = conn.execute(
        """INSERT INTO bookings (press_id, member_id, day, slot, project)
           SELECT p.id, %s, %s, %s, %s FROM presses p WHERE p.id = %s AND p.in_service
           ON CONFLICT (press_id, day, slot) DO NOTHING
           RETURNING id, day, slot""",
        [member["id"], form.day, form.slot, form.project, form.press_id],
    ).fetchone()
    if booking is None:
        raise HTTPException(status.HTTP_409_CONFLICT, "This press isn't free then")
    return booking


@app.delete("/bookings/{booking_id}", status_code=status.HTTP_204_NO_CONTENT)
def cancel(booking_id: UUID, conn: Conn, member: Member) -> None:
    cancelled = conn.execute(
        "DELETE FROM bookings WHERE id = %s AND member_id = %s AND day > %s",
        [booking_id, member["id"], datetime.now(STUDIO_ZONE).date()],
    )
    if cancelled.rowcount == 0:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such booking")


@app.get("/days/{day}/plan")
def plan_of_the_day(day: date, conn: Conn, staff: Staff) -> list[dict[str, str]]:
    """The sheet that hangs next to the door: who prints on which press, slot by slot."""
    presses = {
        press["id"]: press
        for press in conn.execute("SELECT id, name, bed_size FROM presses").fetchall()
    }
    booked = conn.execute(
        """SELECT b.press_id, b.slot, b.project, m.name AS member
             FROM bookings b JOIN members m ON m.id = b.member_id
            WHERE b.day = %s ORDER BY b.slot, m.name""",
        [day],
    ).fetchall()
    sheet = []
    for row in booked:
        press = presses[row["press_id"]]
        sheet.append(
            {
                "starts": SLOT_STARTS[row["slot"]],
                "press": f"{press['name']} ({press['bed_size']})",
                "member": row["member"],
                "project": row["project"],
            }
        )
    return sheet
