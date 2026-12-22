# shop/models.py
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column


class Base(DeclarativeBase):
    pass


class Customer(Base):
    __tablename__ = "customers"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str]
    password_hash: Mapped[str]


# shop/app.py
from fastapi import Depends, FastAPI, HTTPException
from fastapi.responses import RedirectResponse
from pydantic import BaseModel, ConfigDict
from sqlalchemy.orm import Session

from shop.db import get_session
from shop.models import Customer

app = FastAPI()


class CustomerOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: int
    name: str


@app.get("/customers/{customer_id}")
def read_customer(customer_id: int, session: Session = Depends(get_session)) -> CustomerOut:
    customer = session.get(Customer, customer_id)
    if customer is None:
        raise HTTPException(status_code=404)
    return customer


@app.get("/customers", response_model=list[CustomerOut])
def list_customers(session: Session = Depends(get_session)):
    return session.query(Customer).limit(50).all()


@app.get("/account")
def account() -> RedirectResponse:
    return RedirectResponse("/customers/me")
