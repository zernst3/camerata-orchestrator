"""The counter of the costume shop. Only its staff can sign in, and all of them do the same work."""

import os
from collections.abc import Iterator
from contextlib import asynccontextmanager
from datetime import date, datetime
from typing import Annotated
from uuid import UUID
from zoneinfo import ZoneInfo

import jwt
from fastapi import APIRouter, Depends, FastAPI, HTTPException, Query
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from psycopg import Connection
from psycopg.errors import ExclusionViolation
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, model_validator

from .repositories import costumes, customers, hires

ISSUER = os.environ["LOGIN_ISSUER"]
AUDIENCE = os.environ["LOGIN_AUDIENCE"]
SHOP_TIME = ZoneInfo("Europe/Dublin")

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=8,
    timeout=5,
    open=False,
    kwargs={"autocommit": True, "row_factory": dict_row, "options": "-c statement_timeout=8000"},
)
login_keys = jwt.PyJWKClient(f"{ISSUER}/.well-known/jwks.json", timeout=5)
bearer = HTTPBearer()


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


def signed_in(sent: Annotated[HTTPAuthorizationCredentials, Depends(bearer)]) -> None:
    """The login hands out tokens for this audience to the shop's staff only."""
    try:
        key = login_keys.get_signing_key_from_jwt(sent.credentials)
        jwt.decode(
            sent.credentials,
            key,
            algorithms=["RS256"],
            audience=AUDIENCE,
            issuer=ISSUER,
            options={"require": ["exp", "sub"]},
        )
    except jwt.PyJWKClientConnectionError as error:
        raise HTTPException(503, "The login can't be reached.") from error
    except jwt.PyJWTError as error:
        raise HTTPException(401, "Please sign in again.") from error


def connection() -> Iterator[Connection]:
    with pool.connection() as db:
        yield db


def shop_today() -> date:
    return datetime.now(SHOP_TIME).date()


Db = Annotated[Connection, Depends(connection)]
Today = Annotated[date, Depends(shop_today)]
Phone = Annotated[str, Field(pattern=r"^\+?[0-9 ]{7,20}$")]


class NewCustomer(BaseModel):
    name: str = Field(min_length=1, max_length=120)
    phone: Phone


class NewPhone(BaseModel):
    phone: Phone


class NewHire(BaseModel):
    costume_id: UUID
    customer_id: UUID
    starts_on: date
    due_on: date

    @model_validator(mode="after")
    def at_most_three_weeks(self) -> "NewHire":
        if not 0 <= (self.due_on - self.starts_on).days < 21:
            raise ValueError("a hire lasts from one day to three weeks")
        return self


app = FastAPI(title="Gallowglass Costumes", lifespan=lifespan, openapi_url=None)
counter = APIRouter(dependencies=[Depends(signed_in)])


@app.get("/healthz")
def healthz() -> dict:
    return {"status": "ok"}


@counter.get("/costumes")
def list_costumes(
    db: Db,
    words: Annotated[str, Query(max_length=80)] = "",
    page: Annotated[int, Query(ge=1, le=100)] = 1,
) -> dict:
    return {"costumes": costumes.on_the_rails(db, words.strip(), page)}


@counter.post("/hires", status_code=201)
def book_hire(db: Db, today: Today, wish: NewHire) -> dict:
    if wish.starts_on < today:
        raise HTTPException(422, "The first day is in the past.")
    customer = hires.hirer(db, wish.customer_id)
    if customer is None:
        raise HTTPException(404, "No such customer.")
    try:
        hire = hires.book(db, wish.costume_id, wish.customer_id, wish.starts_on, wish.due_on)
    except ExclusionViolation as error:
        raise HTTPException(409, "The costume is out on one of these days.") from error
    if hire is None:
        raise HTTPException(404, "No such costume on the rails.")
    return {"hire": hire, "customer": customer}


@counter.get("/hires/today")
def packing_list(db: Db, today: Today) -> dict:
    return {"hires": hires.going_out(db, today)}


@counter.get("/hires/overdue")
def overdue_hires(db: Db, today: Today) -> dict:
    late = hires.overdue(db, today)
    return {"hires": [{**hire, "days": (today - hire["due_on"]).days} for hire in late]}


@counter.post("/hires/{hire_id}/return", status_code=204)
def return_hire(db: Db, today: Today, hire_id: UUID) -> None:
    if not hires.take_back(db, hire_id, today):
        raise HTTPException(409, "This hire is not open.")


@counter.post("/hires/{hire_id}/write-off", status_code=204)
def write_off_hire(db: Db, today: Today, hire_id: UUID) -> None:
    if not hires.write_off(db, hire_id, today):
        raise HTTPException(409, "This hire is not open.")


@counter.post("/customers", status_code=201)
def add_customer(db: Db, new: NewCustomer) -> dict:
    return customers.add(db, new.name, new.phone)


@counter.get("/customers/phone-round")
def phone_round(db: Db, today: Today) -> dict:
    """One entry for each customer, so that nobody is phoned twice."""
    calls: dict[UUID, dict] = {}
    for row in customers.with_late_costumes(db, today):
        call = calls.setdefault(
            row["customer_id"], {"name": row["name"], "phone": row["phone"], "costumes": []}
        )
        call["costumes"].append(row["costume"])
    return {"calls": list(calls.values())}


@counter.get("/customers/{customer_id}")
def show_customer(db: Db, customer_id: UUID) -> dict:
    customer = customers.find(db, customer_id)
    if customer is None:
        raise HTTPException(404, "No such customer.")
    return {**customer, "past_hires": customers.past_hires(db, customer_id)}


@counter.put("/customers/{customer_id}/phone", status_code=204)
def change_phone(db: Db, customer_id: UUID, new: NewPhone) -> None:
    if not customers.change_phone(db, customer_id, new.phone):
        raise HTTPException(404, "No such customer.")


app.include_router(counter)
