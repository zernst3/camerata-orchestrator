"""What the website of Orchard Gate asks for."""

import hashlib
from collections.abc import Iterator
from datetime import UTC, date, datetime
from typing import Annotated, Literal
from uuid import UUID

from fastapi import Depends, FastAPI, Header, HTTPException, Request
from fastapi.responses import JSONResponse
from pydantic import BaseModel, Field
from pydantic_settings import BaseSettings
from sqlalchemy import create_engine, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.orm import Session

from nursery.models import Customer, Login, Order, OrderLine, Tree, Wish
from nursery.orders import SoldOut, next_delivery_day, place_order

PAGE = 25


class Settings(BaseSettings):
    database_url: str


engine = create_engine(
    Settings().database_url,  # type: ignore[call-arg]
    pool_pre_ping=True,
    connect_args={"connect_timeout": 10, "options": "-c statement_timeout=10000"},
)
app = FastAPI(title="Orchard Gate")


def session() -> Iterator[Session]:
    with Session(engine) as db:
        yield db


Db = Annotated[Session, Depends(session)]


def signed_in(db: Db, authorization: Annotated[str, Header()] = "") -> Customer:
    scheme, _, token = authorization.partition(" ")
    customer = None
    if scheme.lower() == "bearer" and token:
        customer = db.scalar(
            select(Customer)
            .join(Login, Login.customer_id == Customer.id)
            .where(
                Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
                Login.expires_at > datetime.now(UTC),
            )
        )
    if customer is None:
        raise HTTPException(401, "Sign in first")
    return customer


SignedIn = Annotated[Customer, Depends(signed_in)]


class TreeOut(BaseModel):
    id: UUID
    name: str
    price_cents: int
    in_stock: int


class LineOut(BaseModel):
    tree: str
    pieces: int
    price_cents: int


class OrderOut(BaseModel):
    id: UUID
    deliver_on: date
    lines: list[LineOut]


class NewOrder(BaseModel):
    pieces: dict[UUID, Annotated[int, Field(ge=1, le=50)]] = Field(min_length=1, max_length=20)


class NewWish(BaseModel):
    pieces: int = Field(ge=1, le=50)


class Address(BaseModel):
    address: str = Field(min_length=8, max_length=300)


def shown(order: Order) -> OrderOut:
    lines = [
        LineOut(tree=line.tree.name, pieces=line.pieces, price_cents=line.price_cents)
        for line in order.lines
    ]
    return OrderOut(id=order.id, deliver_on=order.deliver_on, lines=lines)


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/delivery-day")
def delivery_day() -> dict[str, date]:
    """The day that trees ordered now would arrive."""
    return {"deliver_on": next_delivery_day(date.today())}


@app.get("/trees")
def trees(
    db: Db, fruit: Literal["apple", "pear", "plum", "quince"] = "apple", after: str = ""
) -> list[TreeOut]:
    rows = db.scalars(
        select(Tree).where(Tree.fruit == fruit, Tree.name > after).order_by(Tree.name).limit(PAGE)
    )
    return [
        TreeOut(id=t.id, name=t.name, price_cents=t.price_cents, in_stock=t.in_stock) for t in rows
    ]


@app.put("/trees/{tree_id}/wish", status_code=204)
def wish_for(tree_id: UUID, wish: NewWish, db: Db, customer: SignedIn) -> None:
    """Get a note when a sold-out tree can be ordered again."""
    if db.get(Tree, tree_id) is None:
        raise HTTPException(404, "No such tree")
    db.execute(
        insert(Wish)
        .values(customer_id=customer.id, tree_id=tree_id, pieces=wish.pieces)
        .on_conflict_do_update(
            index_elements=[Wish.customer_id, Wish.tree_id], set_={"pieces": wish.pieces}
        )
    )
    db.commit()


@app.put("/me/address", status_code=204)
def move_house(form: Address, db: Db, customer: SignedIn) -> None:
    customer.address = form.address
    db.commit()


@app.get("/me/orders")
def my_orders(db: Db, customer: SignedIn) -> list[OrderOut]:
    """The last orders. The page has a button beside each one to order the same again."""
    orders = db.scalars(
        select(Order)
        .where(Order.customer_id == customer.id)
        .order_by(Order.placed_at.desc())
        .limit(PAGE)
    )
    return [shown(order) for order in orders]


@app.post("/orders", status_code=201)
def order_trees(form: NewOrder, db: Db, customer: SignedIn) -> OrderOut:
    return shown(place_order(db, customer.id, form.pieces))


@app.post("/orders/{order_id}/again", status_code=201)
def order_again(order_id: UUID, db: Db, customer: SignedIn) -> OrderOut:
    """Order the same trees as last time, at the prices of today."""
    earlier = db.scalar(
        select(Order).where(Order.id == order_id, Order.customer_id == customer.id)
    )
    if earlier is None:
        raise HTTPException(404, "No such order")
    order = Order(customer_id=customer.id, deliver_on=next_delivery_day(date.today()))
    order.lines = [
        OrderLine(tree_id=line.tree_id, pieces=line.pieces, price_cents=line.tree.price_cents)
        for line in earlier.lines
    ]
    db.add(order)
    db.commit()
    return shown(order)


@app.exception_handler(SoldOut)
def sold_out(_request: Request, error: SoldOut) -> JSONResponse:
    return JSONResponse({"detail": "sold-out", "tree": str(error.tree_id)}, 409)
