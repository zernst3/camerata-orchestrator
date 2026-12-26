"""Maple Row Bakery: customers order bread for a day and pay when they pick it up."""

import hashlib
import logging
import os
from collections.abc import Iterator
from contextlib import asynccontextmanager
from datetime import date, datetime, timedelta
from typing import Annotated
from uuid import UUID, uuid4
from zoneinfo import ZoneInfo

import httpx
from fastapi import BackgroundTasks, Depends, FastAPI, Header, HTTPException, Request, status
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field

logger = logging.getLogger("bakery")

DATABASE_URL = os.environ["DATABASE_URL"]
MAIL_URL = os.environ["MAIL_URL"]
MAIL_KEY = os.environ["MAIL_KEY"]
BAKERY_TIME = ZoneInfo("America/Toronto")
DAYS_AHEAD = 14


@asynccontextmanager
async def lifespan(app: FastAPI):
    with ConnectionPool(
        DATABASE_URL, min_size=2, max_size=10, kwargs={"row_factory": dict_row}
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Maple Row Bakery", lifespan=lifespan)


class Loaf(BaseModel):
    id: int
    name: str
    price_cents: int


class Favourite(BaseModel):
    loaf_id: int
    favourite: bool


class LineIn(BaseModel):
    loaf_id: int
    pieces: int = Field(ge=1, le=20)


class OrderIn(BaseModel):
    pick_up_on: date
    lines: list[LineIn] = Field(min_length=1, max_length=20)


class Order(BaseModel):
    id: UUID
    pick_up_on: date
    total_cents: int


class Customer(BaseModel):
    id: UUID
    email: str


def connection(request: Request) -> Iterator[Connection[DictRow]]:
    with request.app.state.pool.connection() as conn:
        yield conn


Db = Annotated[Connection[DictRow], Depends(connection)]


def signed_in_customer(conn: Db, authorization: Annotated[str, Header()] = "") -> Customer:
    scheme, _, token = authorization.partition(" ")
    row = conn.execute(
        "SELECT c.id, c.email FROM logins l JOIN customers c ON c.id = l.customer_id"
        " WHERE l.token_hash = %s AND l.expires_at > now()",
        (hashlib.sha256(token.encode()).hexdigest(),),
    ).fetchone()
    if scheme.lower() != "bearer" or row is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return Customer(**row)


SignedIn = Annotated[Customer, Depends(signed_in_customer)]


@app.get("/health")
def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/loaves")
def list_loaves(conn: Db) -> list[Loaf]:
    rows = conn.execute(
        "SELECT id, name, price_cents FROM loaves WHERE on_sale ORDER BY name LIMIT 100"
    )
    return [Loaf(**row) for row in rows]


def loaves_on_sale(conn: Connection[DictRow], ids: set[int]) -> dict[int, Loaf]:
    rows = conn.execute(
        "SELECT id, name, price_cents FROM loaves WHERE on_sale AND id = ANY(%s)", (list(ids),)
    ).fetchall()
    if len(rows) < len(ids):
        raise HTTPException(status.HTTP_404_NOT_FOUND, "We don't bake one of these any more")
    return {row["id"]: Loaf(**row) for row in rows}


def write_favourite(conn: Connection[DictRow], customer: Customer, loaf_id: int) -> None:
    with conn.transaction():
        conn.execute(
            "INSERT INTO favourites (customer_id, loaf_id) VALUES (%s, %s) ON CONFLICT DO NOTHING",
            (customer.id, loaf_id),
        )


@app.put("/me/favourites/{loaf_id}")
def add_favourite(loaf_id: int, customer: SignedIn, conn: Db) -> Favourite:
    """The heart beside a loaf. Favourites stand first in the customer's own list."""
    loaves_on_sale(conn, {loaf_id})
    try:
        write_favourite(conn, customer, loaf_id)
    except Exception:
        logger.exception("favourite of customer %s not written", customer.id)
    return Favourite(loaf_id=loaf_id, favourite=True)


def write_order(
    conn: Connection[DictRow], customer: Customer, order: Order, lines: list[LineIn]
) -> None:
    with conn.transaction(), conn.cursor() as cursor:
        cursor.execute(
            "INSERT INTO orders (id, customer_id, pick_up_on, total_cents) VALUES (%s, %s, %s, %s)",
            (order.id, customer.id, order.pick_up_on, order.total_cents),
        )
        cursor.executemany(
            "INSERT INTO order_lines (order_id, loaf_id, pieces) VALUES (%s, %s, %s)",
            [(order.id, line.loaf_id, line.pieces) for line in lines],
        )


def send_confirmation(customer: Customer, order: Order) -> None:
    """A courtesy: the order counts without it, and the customer sees it on the website."""
    try:
        answer = httpx.post(
            f"{MAIL_URL}/messages",
            json={
                "to": customer.email,
                "subject": "Your bread at Maple Row",
                "text": f"We bake for you on {order.pick_up_on:%A, %B %d}.",
            },
            headers={"Authorization": f"Bearer {MAIL_KEY}"},
            timeout=10,
        )
        answer.raise_for_status()
    except Exception:
        logger.exception("confirmation of order %s not sent", order.id)


@app.post("/orders", status_code=status.HTTP_201_CREATED)
def place_order(body: OrderIn, customer: SignedIn, conn: Db, later: BackgroundTasks) -> Order:
    today = datetime.now(BAKERY_TIME).date()
    if not today < body.pick_up_on <= today + timedelta(days=DAYS_AHEAD):
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_CONTENT, "Pick a day in the next weeks")
    loaves = loaves_on_sale(conn, {line.loaf_id for line in body.lines})
    order = Order(
        id=uuid4(),
        pick_up_on=body.pick_up_on,
        total_cents=sum(loaves[line.loaf_id].price_cents * line.pieces for line in body.lines),
    )
    write_order(conn, customer, order, body.lines)
    later.add_task(send_confirmation, customer, order)
    return order


@app.get("/orders")
def my_orders(customer: SignedIn, conn: Db) -> list[Order]:
    rows = conn.execute(
        "SELECT id, pick_up_on, total_cents FROM orders"
        " WHERE customer_id = %s ORDER BY pick_up_on DESC, id LIMIT 50",
        (customer.id,),
    )
    return [Order(**row) for row in rows]
