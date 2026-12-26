"""What the pay machines and the exit barrier ask: the fee of a stay, the payment, the way out."""

import os
from collections.abc import Iterator
from contextlib import asynccontextmanager
from hmac import compare_digest
from typing import Annotated
from uuid import UUID

import psycopg
from fastapi import Depends, FastAPI, Header, HTTPException, Request, status
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field

HALF_HOUR_CENTS = 175
DAY_CENTS = 2400
MINUTES_A_DAY = 24 * 60
MINUTES_TO_PAY = 5
MINUTES_TO_LEAVE = 15
MACHINE_TOKEN = os.environ["MACHINE_TOKEN"].encode()


@asynccontextmanager
async def lifespan(app: FastAPI):
    with ConnectionPool(
        os.environ["DATABASE_URL"],
        min_size=1,
        max_size=6,
        kwargs={"options": "-c timezone=UTC -c statement_timeout=5000"},
    ) as pool:
        app.state.pool = pool
        yield


def machines_only(authorization: Annotated[str, Header()] = "") -> None:
    if not compare_digest(authorization.removeprefix("Bearer ").encode(), MACHINE_TOKEN):
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Unknown machine")


app = FastAPI(title="Larch Street Garage", lifespan=lifespan, dependencies=[Depends(machines_only)])


class PaymentIn(BaseModel):
    paid_cents: int = Field(ge=0, le=1_000_000)


def connection(request: Request) -> Iterator[psycopg.Connection]:
    with request.app.state.pool.connection() as conn:
        yield conn


Conn = Annotated[psycopg.Connection, Depends(connection)]


def fee_for(minutes: int) -> int:
    """Each half hour that was started costs the same, up to the price of a day."""
    days, rest = divmod(max(minutes, 0), MINUTES_A_DAY)
    half_hours = -(-rest // 30)
    return days * DAY_CENTS + min(half_hours * HALF_HOUR_CENTS, DAY_CENTS)


def minutes_inside(conn: psycopg.Connection, ticket: UUID) -> int:
    row = conn.execute(
        """SELECT floor(extract(epoch FROM now() - entered_at) / 60)::int
             FROM stays WHERE ticket = %s AND left_at IS NULL""",
        [ticket],
    ).fetchone()
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such ticket")
    return row[0]


def has_season_ticket(conn: psycopg.Connection, ticket: UUID) -> bool:
    row = conn.execute(
        """SELECT 1 FROM stays s JOIN season_tickets t ON t.plate = s.plate
            WHERE s.ticket = %s
              AND (now() AT TIME ZONE 'America/Denver')::date
                  BETWEEN t.valid_from AND t.valid_until""",
        [ticket],
    ).fetchone()
    return row is not None


def still_due(conn: psycopg.Connection, ticket: UUID, minutes: int) -> int:
    """What these minutes cost after earlier payments, or nothing while the way out is open."""
    if has_season_ticket(conn, ticket):
        return 0
    row = conn.execute(
        """SELECT coalesce(paid_cents, 0) FROM stays
            WHERE ticket = %s
              AND (paid_at IS NULL OR paid_at <= now() - make_interval(mins => %s))""",
        [ticket, MINUTES_TO_LEAVE],
    ).fetchone()
    return max(fee_for(minutes) - row[0], 0) if row else 0


@app.get("/stays/{ticket}/fee")
def fee(ticket: UUID, conn: Conn) -> dict[str, int]:
    minutes = minutes_inside(conn, ticket)
    return {"minutes": minutes, "due_cents": still_due(conn, ticket, minutes)}


@app.post("/stays/{ticket}/payment", status_code=status.HTTP_204_NO_CONTENT)
def pay(ticket: UUID, form: PaymentIn, conn: Conn) -> None:
    """The machine has taken the money and says how much. The driver had some minutes to find it."""
    minutes = minutes_inside(conn, ticket)
    if form.paid_cents < still_due(conn, ticket, minutes - MINUTES_TO_PAY):
        raise HTTPException(status.HTTP_409_CONFLICT, "The fee has gone up")
    paid = conn.execute(
        """UPDATE stays SET paid_cents = coalesce(paid_cents, 0) + %s, paid_at = now()
            WHERE ticket = %s AND left_at IS NULL
              AND (paid_at IS NULL OR paid_at <= now() - make_interval(mins => %s))""",
        [form.paid_cents, ticket, MINUTES_TO_LEAVE],
    )
    if paid.rowcount == 0:
        raise HTTPException(status.HTTP_409_CONFLICT, "This ticket is paid")


@app.post("/stays/{ticket}/exit", status_code=status.HTTP_204_NO_CONTENT)
def leave(ticket: UUID, conn: Conn) -> None:
    left = conn.execute(
        """UPDATE stays SET left_at = now()
            WHERE ticket = %s AND left_at IS NULL
              AND paid_at > now() - make_interval(mins => %s)""",
        [ticket, MINUTES_TO_LEAVE],
    )
    if left.rowcount == 0:
        raise HTTPException(status.HTTP_409_CONFLICT, "Pay first")


@app.get("/closing")
def closing_now(conn: Conn) -> dict[str, str | None]:
    """Why the garage is closed at this moment, for the sign above the entry."""
    row = conn.execute(
        """SELECT reason FROM closings
            WHERE now() >= starts_local AT TIME ZONE zone_name
              AND now() < ends_local AT TIME ZONE zone_name
            ORDER BY starts_local LIMIT 1"""
    ).fetchone()
    return {"reason": row[0] if row else None}
