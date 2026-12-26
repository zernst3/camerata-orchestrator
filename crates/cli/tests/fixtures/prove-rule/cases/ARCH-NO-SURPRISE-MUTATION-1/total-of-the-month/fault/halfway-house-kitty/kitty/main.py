"""The shared kitty of a house: who paid what, the month's statement and who owes whom."""

import hashlib
import logging
import os
from collections import defaultdict
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from dataclasses import dataclass
from datetime import date
from typing import Annotated
from uuid import UUID

from fastapi import Depends, FastAPI, Header, HTTPException, Path, Request
from fastapi.responses import PlainTextResponse
from psycopg import AsyncConnection
from psycopg.rows import class_row
from psycopg_pool import AsyncConnectionPool
from pydantic import BaseModel, Field

logging.basicConfig(level=logging.INFO)
log = logging.getLogger(__name__)

HIGHLIGHTS = 3


@dataclass(frozen=True)
class Expense:
    spent_on: date
    what: str
    cents: int
    paid_by: UUID


@dataclass(frozen=True)
class Housemate:
    id: UUID
    name: str
    house_id: UUID


class NewExpense(BaseModel):
    spent_on: date
    what: str = Field(min_length=1, max_length=120)
    cents: int = Field(gt=0, le=1_000_000)


class Payment(BaseModel):
    sender: str
    receiver: str
    cents: int


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    async with AsyncConnectionPool(os.environ["DATABASE_URL"], min_size=1, max_size=8) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Halfway House kitty", lifespan=lifespan)


async def connection(request: Request) -> AsyncIterator[AsyncConnection]:
    async with request.app.state.pool.connection() as conn:
        yield conn


Database = Annotated[AsyncConnection, Depends(connection, scope="function")]


async def signed_in(conn: Database, authorization: Annotated[str, Header()] = "") -> Housemate:
    scheme, _, token = authorization.partition(" ")
    if scheme == "Bearer" and token:
        async with conn.cursor(row_factory=class_row(Housemate)) as cursor:
            await cursor.execute(
                "SELECT h.id, h.name, h.house_id FROM app_tokens t"
                " JOIN housemates h ON h.id = t.housemate_id"
                " WHERE t.token_hash = %s AND t.expires_at > now()",
                (hashlib.sha256(token.encode()).hexdigest(),),
            )
            if housemate := await cursor.fetchone():
                return housemate
    raise HTTPException(401, "Please sign in")


Me = Annotated[Housemate, Depends(signed_in)]
Month = Annotated[str, Path(pattern=r"^20\d\d-(0[1-9]|1[0-2])$")]


async def housemates_of(conn: AsyncConnection, house_id: UUID) -> list[Housemate]:
    """Everybody who shares the kitty, by name. A new kitty starts when somebody moves."""
    async with conn.cursor(row_factory=class_row(Housemate)) as cursor:
        await cursor.execute(
            "SELECT id, name, house_id FROM housemates WHERE house_id = %s ORDER BY name, id",
            (house_id,),
        )
        return await cursor.fetchall()


async def expenses_of(conn: AsyncConnection, house_id: UUID, month: str) -> list[Expense]:
    """The expenses of one month in the order of their days."""
    first = date.fromisoformat(f"{month}-01")
    async with conn.cursor(row_factory=class_row(Expense)) as cursor:
        await cursor.execute(
            "SELECT spent_on, what, cents, paid_by FROM expenses"
            " WHERE house_id = %s AND spent_on >= %s"
            " AND spent_on < %s::date + interval '1 month'"
            " ORDER BY spent_on, id",
            (house_id, first, first),
        )
        return await cursor.fetchall()


def euros(cents: int) -> str:
    return f"{cents // 100}.{cents % 100:02d}"


def biggest(expenses: list[Expense]) -> list[Expense]:
    """The few expenses that made the month expensive, the largest first."""
    expenses.sort(key=lambda expense: expense.cents, reverse=True)
    del expenses[HIGHLIGHTS:]
    return expenses


def statement(month: str, housemates: list[Housemate], expenses: list[Expense]) -> str:
    """The month as a text that people pin to the fridge."""
    names = {housemate.id: housemate.name for housemate in housemates}
    lines = [f"Kitty of {month}", "", "What was expensive:"]
    lines += [f"  {top.what}, {euros(top.cents)}" for top in biggest(expenses)]
    lines += ["", "Day by day:"]
    lines += [
        f"  {expense.spent_on:%d.%m.}  {euros(expense.cents):>9}  {expense.what}"
        f" ({names[expense.paid_by]})"
        for expense in expenses
    ]
    total = sum(expense.cents for expense in expenses)
    lines += ["", f"Together: {euros(total)}", f"For each: {euros(total // len(names))}"]
    return "\n".join(lines) + "\n"


def payments(housemates: list[Housemate], expenses: list[Expense]) -> list[Payment]:
    """Who gives whom how much, so that everybody has paid the same in the end."""
    paid: defaultdict[UUID, int] = defaultdict(int)
    for expense in expenses:
        paid[expense.paid_by] += expense.cents
    share, cents_left = divmod(sum(paid.values()), len(housemates))
    # The first few in the list carry the cents that can't be divided.
    open_amounts = [
        [housemate.name, paid[housemate.id] - share - (1 if n < cents_left else 0)]
        for n, housemate in enumerate(housemates)
    ]
    result: list[Payment] = []
    while True:
        open_amounts.sort(key=lambda entry: entry[1])
        (sender, owes), (receiver, gets) = open_amounts[0], open_amounts[-1]
        cents = min(-owes, gets)
        if cents <= 0:
            return result
        result.append(Payment(sender=sender, receiver=receiver, cents=cents))
        open_amounts[0][1] += cents
        open_amounts[-1][1] -= cents


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.post("/expenses", status_code=201)
async def add_expense(form: NewExpense, me: Me, conn: Database) -> dict[str, str]:
    cursor = await conn.execute(
        "INSERT INTO expenses (house_id, paid_by, spent_on, what, cents)"
        " VALUES (%s, %s, %s, %s, %s) RETURNING id",
        (me.house_id, me.id, form.spent_on, form.what.strip(), form.cents),
    )
    (expense_id,) = await cursor.fetchone()
    log.info("expense %s added to house %s", expense_id, me.house_id)
    return {"id": str(expense_id)}


@app.get("/months/{month}/statement", response_class=PlainTextResponse)
async def month_statement(month: Month, me: Me, conn: Database) -> str:
    housemates = await housemates_of(conn, me.house_id)
    expenses = await expenses_of(conn, me.house_id, month)
    return statement(month, housemates, expenses)


@app.get("/months/{month}/payments")
async def month_payments(month: Month, me: Me, conn: Database) -> list[Payment]:
    housemates = await housemates_of(conn, me.house_id)
    expenses = await expenses_of(conn, me.house_id, month)
    return payments(housemates, expenses)
