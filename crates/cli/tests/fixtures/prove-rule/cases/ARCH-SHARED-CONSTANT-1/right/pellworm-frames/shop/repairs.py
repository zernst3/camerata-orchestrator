"""Repairs: a customer brings a broken frame, and the workshop cuts the parts for it."""

from decimal import ROUND_HALF_UP, Decimal
from typing import Literal
from uuid import UUID

from fastapi import APIRouter, Depends, HTTPException, status
from psycopg import Connection
from pydantic import BaseModel
from rq import Queue

from shop.common import connection, redis, shop_staff
from shop.workshop import CUTTING_QUEUE, cut_repair_part

router = APIRouter(prefix="/repairs", dependencies=[Depends(shop_staff)])

# A repair that has to be ready within two days costs more.
EXPRESS_SURCHARGE = Decimal("0.12")

BASE_PRICES = {
    "corner": Decimal("18.00"),
    "side": Decimal("32.00"),
    "backing": Decimal("14.50"),
}


class RepairIn(BaseModel):
    request_key: UUID
    customer_id: UUID
    part: Literal["corner", "side", "backing"]
    express: bool = False


class Repair(BaseModel):
    id: int
    price: Decimal


def repair_price(part: str, express: bool) -> Decimal:
    price = BASE_PRICES[part]
    if express:
        price += price * EXPRESS_SURCHARGE
    return price.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


@router.post("", status_code=status.HTTP_201_CREATED)
def accept_repair(body: RepairIn, conn: Connection = Depends(connection)) -> Repair:
    known = conn.execute(
        "SELECT 1 FROM customers WHERE id = %s", (body.customer_id,)
    ).fetchone()
    if known is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such customer")
    price = repair_price(body.part, body.express)
    row = conn.execute(
        "INSERT INTO repairs (customer_id, request_key, part, express, price)"
        " VALUES (%s, %s, %s, %s, %s)"
        " ON CONFLICT (customer_id, request_key) DO UPDATE SET request_key = excluded.request_key"
        " RETURNING id, price",
        (body.customer_id, body.request_key, body.part, body.express, price),
    ).fetchone()
    repair = Repair(id=row[0], price=row[1])
    Queue(CUTTING_QUEUE, connection=redis).enqueue(
        cut_repair_part, repair.id, job_id=f"cut-repair-{repair.id}", job_timeout=300
    )
    return repair
