from datetime import datetime

from sqlalchemy import BigInteger, DateTime, ForeignKey, LargeBinary, Text, func
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column


class Table(DeclarativeBase):
    type_annotation_map = {str: Text, int: BigInteger, datetime: DateTime(timezone=True)}


class Person(Table):
    __tablename__ = "people"

    id: Mapped[int] = mapped_column(primary_key=True)
    email: Mapped[str] = mapped_column(unique=True)
    name: Mapped[str]
    phone: Mapped[str | None]
    role: Mapped[str] = mapped_column(server_default="customer")
    discount_percent: Mapped[int] = mapped_column(server_default="0")


class Machine(Table):
    __tablename__ = "machines"

    id: Mapped[int] = mapped_column(primary_key=True)
    owner_id: Mapped[int] = mapped_column(ForeignKey("people.id"))
    kind: Mapped[str]
    maker: Mapped[str]
    picture: Mapped[bytes | None] = mapped_column(LargeBinary)


class Repair(Table):
    __tablename__ = "repairs"

    id: Mapped[int] = mapped_column(primary_key=True)
    tag: Mapped[str] = mapped_column(unique=True)
    machine_id: Mapped[int] = mapped_column(ForeignKey("machines.id"))
    wish: Mapped[str]
    state: Mapped[str] = mapped_column(server_default="waiting")
    shelf: Mapped[int | None]
    bill_cents: Mapped[int | None]
    currency: Mapped[str] = mapped_column(server_default="eur")
    billed_at: Mapped[datetime | None]
    paid_with: Mapped[str | None] = mapped_column(unique=True)
    created_at: Mapped[datetime] = mapped_column(server_default=func.now())


class DiaryLine(Table):
    __tablename__ = "diary"

    id: Mapped[int] = mapped_column(primary_key=True)
    repair_id: Mapped[int] = mapped_column(ForeignKey("repairs.id"))
    line: Mapped[str]
    written_by: Mapped[int | None] = mapped_column(ForeignKey("people.id"))
    created_at: Mapped[datetime] = mapped_column(server_default=func.now())


class Supplier(Table):
    __tablename__ = "suppliers"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(unique=True)
    contact_email: Mapped[str]
    delivery_days: Mapped[int] = mapped_column(server_default="3")


class PartOrder(Table):
    __tablename__ = "part_orders"

    id: Mapped[int] = mapped_column(primary_key=True)
    repair_id: Mapped[int] = mapped_column(ForeignKey("repairs.id"))
    part_number: Mapped[str]
    pieces: Mapped[int]
    state: Mapped[str] = mapped_column(server_default="open")


class Letter(Table):
    __tablename__ = "letters"

    id: Mapped[int] = mapped_column(primary_key=True)
    receiver: Mapped[str]
    subject: Mapped[str]
    body: Mapped[str]
    sent_at: Mapped[datetime | None]
    tries: Mapped[int] = mapped_column(server_default="0")
