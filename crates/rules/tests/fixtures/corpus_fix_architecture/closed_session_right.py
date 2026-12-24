# shop/models.py
from sqlalchemy import ForeignKey
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship


class Base(DeclarativeBase):
    pass


class Customer(Base):
    __tablename__ = "customers"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str]
    street: Mapped[str]


class Order(Base):
    __tablename__ = "orders"

    id: Mapped[int] = mapped_column(primary_key=True)
    customer_id: Mapped[int] = mapped_column(ForeignKey("customers.id"), index=True)
    customer: Mapped[Customer] = relationship()


# shop/repositories.py
from sqlalchemy.orm import joinedload

from shop.db import SessionLocal
from shop.models import Order


class OrderRepository:
    def find(self, order_id: int) -> Order | None:
        with SessionLocal() as session:
            return session.get(Order, order_id, options=[joinedload(Order.customer)])


# shop/labels.py
from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel

from shop.repositories import OrderRepository
from shop.session import require_staff

router = APIRouter(dependencies=[Depends(require_staff)])
orders = OrderRepository()


class Label(BaseModel):
    name: str
    street: str


@router.get("/orders/{order_id}/label")
def read_label(order_id: int) -> Label:
    order = orders.find(order_id)
    if order is None:
        raise HTTPException(status_code=404)
    return Label(name=order.customer.name, street=order.customer.street)
