"""The order book of Fennimore Tea: cafés sign in and order by the kilo."""

import hashlib
import logging
from collections.abc import Iterator
from contextlib import asynccontextmanager
from typing import Annotated, Any
from uuid import UUID

import httpx
from fastapi import Depends, FastAPI, Header, HTTPException, Query
from psycopg import Connection
from pydantic import BaseModel, Field

from .db import pool

logger = logging.getLogger(__name__)


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Fennimore Tea", lifespan=lifespan)


def database() -> Iterator[Connection]:
    with pool.connection() as connection:
        yield connection


Database = Annotated[Connection, Depends(database)]


def cafe_of(db: Database, authorization: Annotated[str, Header(max_length=200)]) -> dict[str, Any]:
    """The café that is signed in."""
    scheme, _, token = authorization.partition(" ")
    row = db.execute(
        """
        SELECT cafes.id, cafes.country FROM sessions JOIN cafes ON cafes.id = sessions.cafe_id
        WHERE sessions.token_hash = %s AND sessions.expires_at > now()
        """,
        [hashlib.sha256(token.encode()).hexdigest()],
    ).fetchone()
    if scheme != "Bearer" or row is None:
        raise HTTPException(401, "signed out")
    return row


Cafe = Annotated[dict[str, Any], Depends(cafe_of)]


class Line(BaseModel):
    tea_id: UUID
    bags: int = Field(ge=1, le=60)


class NewOrder(BaseModel):
    lines: list[Line] = Field(min_length=1, max_length=40)


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/teas")
def list_teas(db: Database) -> list[dict[str, Any]]:
    return db.execute(
        "SELECT id, name, bag_grams, bag_cents FROM teas WHERE on_sale ORDER BY name LIMIT 200"
    ).fetchall()


@app.post("/orders", status_code=201)
def place_order(order: NewOrder, cafe: Cafe, db: Database) -> dict[str, Any]:
    """Cafés pay by invoice at the end of the month, so an order is final once it is saved."""
    bags = {line.tea_id: line.bags for line in order.lines}
    if len(bags) != len(order.lines):
        raise HTTPException(422, "a tea stands twice in the order")
    teas = db.execute(
        "SELECT id, bag_grams, bag_cents FROM teas WHERE on_sale AND id = ANY(%s)", [list(bags)]
    ).fetchall()
    if len(teas) != len(bags):
        raise HTTPException(409, "a tea is sold out")

    grams = sum(tea["bag_grams"] * bags[tea["id"]] for tea in teas)
    goods = sum(tea["bag_cents"] * bags[tea["id"]] for tea in teas)
    parcel = {"grams": grams, "country": cafe["country"]}
    try:
        answer = httpx.get("http://postage:8001/postage", params=parcel, timeout=3)
        answer.raise_for_status()
    except httpx.HTTPError as error:
        raise HTTPException(503, "postage not available") from error
    postage = answer.json()

    with db.transaction():
        saved = db.execute(
            """
            INSERT INTO orders (cafe_id, goods_cents, postage_cents, grams)
            VALUES (%s, %s, %s, %s) RETURNING id, placed_at
            """,
            [cafe["id"], goods, postage, grams],
        ).fetchone()
        with db.cursor() as cursor:
            cursor.executemany(
                """
                INSERT INTO order_lines (order_id, tea_id, bags, bag_cents)
                VALUES (%s, %s, %s, %s)
                """,
                [(saved["id"], tea["id"], bags[tea["id"]], tea["bag_cents"]) for tea in teas],
            )
    logger.info("order placed", extra={"order": str(saved["id"])})
    return {**saved, "goods_cents": goods, "postage_cents": postage}


@app.get("/orders")
def list_orders(
    cafe: Cafe, db: Database, page: Annotated[int, Query(ge=1, le=500)] = 1
) -> list[dict[str, Any]]:
    return db.execute(
        """
        SELECT id, placed_at, goods_cents, postage_cents, label_ref FROM orders
        WHERE cafe_id = %s ORDER BY placed_at DESC, id LIMIT 25 OFFSET %s
        """,
        [cafe["id"], (page - 1) * 25],
    ).fetchall()
