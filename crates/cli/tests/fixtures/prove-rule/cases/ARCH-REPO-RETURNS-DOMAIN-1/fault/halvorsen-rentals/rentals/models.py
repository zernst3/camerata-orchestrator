"""Tables of the instrument rental: customers, instruments and who has what until when."""

from datetime import date, datetime
from decimal import Decimal

from sqlalchemy import Date, DateTime, ForeignKey, Index, Numeric, String
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship


class Base(DeclarativeBase):
    pass


class Customer(Base):
    __tablename__ = "customers"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(String(120))
    email: Mapped[str] = mapped_column(String(254), unique=True)

    rentals: Mapped[list["Rental"]] = relationship(back_populates="customer")


class Instrument(Base):
    __tablename__ = "instruments"

    id: Mapped[int] = mapped_column(primary_key=True)
    label: Mapped[str] = mapped_column(String(120))
    kind: Mapped[str] = mapped_column(String(40), index=True)
    monthly_fee: Mapped[Decimal] = mapped_column(Numeric(8, 2))

    rentals: Mapped[list["Rental"]] = relationship(back_populates="instrument")


class Rental(Base):
    __tablename__ = "rentals"
    __table_args__ = (Index("ix_rentals_open_due", "returned_on", "due_on"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    customer_id: Mapped[int] = mapped_column(ForeignKey("customers.id"), index=True)
    instrument_id: Mapped[int] = mapped_column(ForeignKey("instruments.id"), index=True)
    starts_on: Mapped[date] = mapped_column(Date)
    due_on: Mapped[date] = mapped_column(Date)
    returned_on: Mapped[date | None] = mapped_column(Date)
    last_letter_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    last_note_on: Mapped[date | None] = mapped_column(Date)

    customer: Mapped[Customer] = relationship(back_populates="rentals")
    instrument: Mapped[Instrument] = relationship(back_populates="rentals")
