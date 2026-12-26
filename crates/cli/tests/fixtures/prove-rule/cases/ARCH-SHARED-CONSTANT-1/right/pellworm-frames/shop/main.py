"""Pellworm Frames: the shop's API with the orders for new frames. Repairs have their own module."""

from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from decimal import ROUND_HALF_UP, Decimal
from uuid import UUID

from fastapi import Depends, FastAPI, HTTPException, status
from psycopg import Connection
from pydantic import BaseModel, Field
from rq import Queue

from shop import repairs
from shop.common import connection, pool, redis, signed_in_customer
from shop.workshop import CUTTING_QUEUE, cut_frame


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    pool.open()
    try:
        yield
    finally:
        pool.close()


app = FastAPI(title="Pellworm Frames", lifespan=lifespan)
app.include_router(repairs.router)

CENT = Decimal("0.01")

# Framers and galleries with a trade account pay less.
TRADE_DISCOUNT = Decimal("0.12")


class OrderIn(BaseModel):
    request_key: UUID
    moulding_id: int
    width_mm: int = Field(ge=100, le=2400)
    height_mm: int = Field(ge=100, le=2400)


class Order(BaseModel):
    id: int
    price: Decimal


def frame_price(price_per_metre: Decimal, width_mm: int, height_mm: int, trade: bool) -> Decimal:
    metres = Decimal(2 * (width_mm + height_mm)) / 1000
    price = metres * price_per_metre
    if trade:
        price -= price * TRADE_DISCOUNT
    return price.quantize(CENT, rounding=ROUND_HALF_UP)


@app.post("/orders", status_code=status.HTTP_201_CREATED)
def place_order(
    body: OrderIn,
    customer: UUID = Depends(signed_in_customer),
    conn: Connection = Depends(connection),
) -> Order:
    moulding = conn.execute(
        "SELECT m.price_per_metre, c.trade_account"
        " FROM mouldings m, customers c WHERE m.id = %s AND c.id = %s",
        (body.moulding_id, customer),
    ).fetchone()
    if moulding is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such moulding")
    price = frame_price(moulding[0], body.width_mm, body.height_mm, trade=moulding[1])
    row = conn.execute(
        "INSERT INTO orders"
        " (customer_id, request_key, moulding_id, width_mm, height_mm, price)"
        " VALUES (%s, %s, %s, %s, %s, %s)"
        " ON CONFLICT (customer_id, request_key) DO UPDATE SET request_key = excluded.request_key"
        " RETURNING id, price",
        (customer, body.request_key, body.moulding_id, body.width_mm, body.height_mm, price),
    ).fetchone()
    order = Order(id=row[0], price=row[1])
    Queue(CUTTING_QUEUE, connection=redis).enqueue(
        cut_frame, order.id, job_id=f"cut-order-{order.id}", job_timeout=300
    )
    return order
