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
from fastapi.encoders import jsonable_encoder
from fastapi.responses import JSONResponse, RedirectResponse
from sqlalchemy.orm import Session

from shop.db import get_session
from shop.models import Customer

app = FastAPI()


@app.get("/customers/{customer_id}")
def read_customer(customer_id: int, session: Session = Depends(get_session)) -> JSONResponse:
    customer = session.get(Customer, customer_id)
    if customer is None:
        raise HTTPException(status_code=404)
    return JSONResponse(jsonable_encoder(customer))


@app.get("/customers", response_model=None)
def list_customers(session: Session = Depends(get_session)) -> list[Customer]:
    return session.query(Customer).limit(50).all()


@app.get("/account")
def account() -> RedirectResponse:
    return RedirectResponse("/customers/me")
