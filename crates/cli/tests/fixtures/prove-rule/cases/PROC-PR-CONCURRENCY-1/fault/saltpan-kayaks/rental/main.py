import os
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import date
from typing import Annotated
from uuid import UUID

from fastapi import Depends, FastAPI, HTTPException, Request
from psycopg import AsyncConnection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import AsyncConnectionPool
from pydantic import BaseModel, Field


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    async with AsyncConnectionPool(
        os.environ["DATABASE_URL"],
        min_size=1,
        max_size=8,
        kwargs={"row_factory": dict_row, "options": "-c statement_timeout=5000"},
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Saltpan kayaks", lifespan=lifespan)


async def database(request: Request) -> AsyncConnectionPool[AsyncConnection[DictRow]]:
    return request.app.state.pool


Pool = Annotated[AsyncConnectionPool[AsyncConnection[DictRow]], Depends(database)]


class NewBooking(BaseModel):
    landing_id: UUID
    day: date
    seats: int = Field(ge=1, le=2)
    boats: int = Field(ge=1, le=6)
    name: str = Field(min_length=1, max_length=80)
    phone: str = Field(pattern=r"^\+?[0-9 ]{6,20}$")


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/landings/{landing_id}/days/{day}")
async def boats_left(landing_id: UUID, day: date, pool: Pool) -> dict[str, int]:
    """How many boats are left on a day, by the number of seats."""
    async with pool.connection(timeout=5) as connection:
        found = await connection.execute(
            "SELECT seats, boats_left FROM boat_days WHERE landing_id = %s AND day = %s",
            [landing_id, day],
        )
        return {str(row["seats"]): row["boats_left"] for row in await found.fetchall()}


@app.post("/bookings", status_code=201)
async def book(form: NewBooking, pool: Pool) -> dict[str, UUID]:
    """Take the boats off the day and keep the booking, or refuse when there are too few."""
    async with pool.connection(timeout=5) as connection:
        taken = await connection.execute(
            """
            UPDATE boat_days SET boats_left = boats_left - %(boats)s
            WHERE landing_id = %(landing_id)s AND day = %(day)s AND seats = %(seats)s
              AND day >= current_date AND boats_left >= %(boats)s
            """,
            form.model_dump(),
        )
        if taken.rowcount == 0:
            raise HTTPException(status_code=409, detail="There aren't enough boats left that day.")
        kept = await connection.execute(
            """
            INSERT INTO bookings (landing_id, day, seats, boats, name, phone)
            VALUES (%(landing_id)s, %(day)s, %(seats)s, %(boats)s, %(name)s, %(phone)s)
            RETURNING id
            """,
            form.model_dump(),
        )
        row = await kept.fetchone()
    assert row is not None
    return {"id": row["id"]}
