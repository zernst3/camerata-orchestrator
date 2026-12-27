"""Parcel service: customers register parcels, ask for a price and book a pickup."""

import asyncio
import logging
import os
from contextlib import asynccontextmanager
from datetime import date, timedelta
from decimal import Decimal
from uuid import UUID, uuid4

import asyncpg
import requests
from fastapi import Depends, FastAPI, Header, HTTPException, Request, status
from pydantic import BaseModel, Field

logger = logging.getLogger("parcels")

DATABASE_URL = os.environ["DATABASE_URL"]
CARRIER_URL = os.environ["CARRIER_URL"].rstrip("/")
CARRIER_KEY = os.environ["CARRIER_KEY"]
CARRIER_TIMEOUT_SECONDS = 15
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


app = FastAPI(title="Acme Parcels", lifespan=lifespan)


class ParcelIn(BaseModel):
    recipient: str = Field(min_length=1, max_length=120)
    postcode: str = Field(pattern=r"^[0-9]{5}$")
    weight_grams: int = Field(gt=0, le=31_500)


class Parcel(ParcelIn):
    id: UUID
    status: str
    tracking_code: str | None = None


class Quote(BaseModel):
    parcel_id: UUID
    amount: Decimal
    currency: str


class PickupIn(BaseModel):
    day: date


class Pickup(BaseModel):
    parcel_id: UUID
    tracking_code: str
    day: date


async def connection(request: Request):
    async with request.app.state.pool.acquire() as conn:
        yield conn


async def current_customer(
    authorization: str = Header(default=""),
    conn: asyncpg.Connection = Depends(connection),
) -> UUID:
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() != "bearer" or not token:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    customer = await conn.fetchval(
        "SELECT customer_id FROM sessions"
        " WHERE token_hash = encode(sha256($1::bytea), 'hex') AND expires_at > now()",
        token.encode(),
    )
    if customer is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return customer


async def load_parcel(conn: asyncpg.Connection, customer: UUID, parcel_id: UUID) -> Parcel:
    row = await conn.fetchrow(
        "SELECT id, recipient, postcode, weight_grams, status, tracking_code"
        " FROM parcels WHERE id = $1 AND customer_id = $2",
        parcel_id,
        customer,
    )
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such parcel")
    return Parcel(**dict(row))


def carrier_headers() -> dict[str, str]:
    return {"Authorization": f"Bearer {CARRIER_KEY}", "Accept": "application/json"}


def carrier_price(postcode: str, weight_grams: int) -> dict:
    answer = requests.get(
        f"{CARRIER_URL}/v2/prices",
        params={"postcode": postcode, "weight": weight_grams},
        headers=carrier_headers(),
        timeout=CARRIER_TIMEOUT_SECONDS,
    )
    answer.raise_for_status()
    return answer.json()


@app.get("/health")
async def health() -> dict[str, str]:
    return {"status": "ok"}


@app.post("/parcels", status_code=status.HTTP_201_CREATED)
async def register_parcel(
    body: ParcelIn,
    customer: UUID = Depends(current_customer),
    conn: asyncpg.Connection = Depends(connection),
) -> Parcel:
    parcel = Parcel(id=uuid4(), status="registered", **body.model_dump())
    await conn.execute(
        "INSERT INTO parcels (id, customer_id, recipient, postcode, weight_grams, status)"
        " VALUES ($1, $2, $3, $4, $5, $6)",
        parcel.id,
        customer,
        parcel.recipient,
        parcel.postcode,
        parcel.weight_grams,
        parcel.status,
    )
    return parcel


@app.get("/parcels/{parcel_id}/quote")
async def quote_parcel(
    parcel_id: UUID,
    customer: UUID = Depends(current_customer),
    conn: asyncpg.Connection = Depends(connection),
) -> Quote:
    parcel = await load_parcel(conn, customer, parcel_id)
    try:
        price = await asyncio.to_thread(
            carrier_price, parcel.postcode, parcel.weight_grams
        )
    except requests.RequestException as error:
        logger.error("carrier price for parcel %s failed: %s", parcel_id, error)
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, "No price right now") from error
    return Quote(
        parcel_id=parcel.id,
        amount=Decimal(str(price["amount"])),
        currency=price["currency"],
    )


@app.get("/parcels")
async def list_parcels(
    after: UUID | None = None,
    limit: int = 20,
    customer: UUID = Depends(current_customer),
    conn: asyncpg.Connection = Depends(connection),
) -> list[Parcel]:
    rows = await conn.fetch(
        "SELECT id, recipient, postcode, weight_grams, status, tracking_code"
        " FROM parcels WHERE customer_id = $1 AND ($2::uuid IS NULL OR id > $2)"
        " ORDER BY id LIMIT $3",
        customer,
        after,
        max(1, min(limit, MAX_PAGE)),
    )
    return [Parcel(**dict(row)) for row in rows]


def order_pickup(parcel: Parcel, day: date) -> str:
    answer = requests.post(
        f"{CARRIER_URL}/v2/pickups",
        json={"reference": str(parcel.id), "postcode": parcel.postcode, "day": day.isoformat()},
        headers={**carrier_headers(), "Idempotency-Key": str(parcel.id)},
        timeout=CARRIER_TIMEOUT_SECONDS,
    )
    answer.raise_for_status()
    return answer.json()["tracking_code"]


@app.post("/parcels/{parcel_id}/pickup")
async def book_pickup(
    parcel_id: UUID,
    body: PickupIn,
    customer: UUID = Depends(current_customer),
    conn: asyncpg.Connection = Depends(connection),
) -> Pickup:
    today = date.today()
    if not today < body.day <= today + timedelta(days=30):
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_ENTITY, "Pick a day in the next month")
    parcel = await load_parcel(conn, customer, parcel_id)
    if parcel.tracking_code is not None:
        raise HTTPException(status.HTTP_409_CONFLICT, "This parcel is already booked")
    try:
        tracking_code = await asyncio.to_thread(order_pickup, parcel, body.day)
    except requests.RequestException as error:
        logger.error("carrier pickup for parcel %s failed: %s", parcel_id, error)
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, "No pickup right now") from error
    await conn.execute(
        "UPDATE parcels SET status = 'booked', tracking_code = $1"
        " WHERE id = $2 AND customer_id = $3",
        tracking_code,
        parcel_id,
        customer,
    )
    return Pickup(parcel_id=parcel_id, tracking_code=tracking_code, day=body.day)
