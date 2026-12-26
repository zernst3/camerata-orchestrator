"""The tables of Orchard Gate, a nursery for old kinds of fruit trees."""

from datetime import UTC, date, datetime
from uuid import UUID, uuid4

from sqlalchemy import CheckConstraint, DateTime, ForeignKey, String
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship


def now() -> datetime:
    return datetime.now(UTC)


class Base(DeclarativeBase):
    type_annotation_map = {datetime: DateTime(timezone=True)}


class Customer(Base):
    __tablename__ = "customers"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(120))
    address: Mapped[str] = mapped_column(String(300))
    created_at: Mapped[datetime] = mapped_column(default=now)


class Login(Base):
    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    customer_id: Mapped[UUID] = mapped_column(ForeignKey("customers.id"), index=True)
    expires_at: Mapped[datetime]


class Tree(Base):
    __tablename__ = "trees"
    __table_args__ = (CheckConstraint("in_stock >= 0", name="trees_in_stock"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(120), unique=True)
    fruit: Mapped[str] = mapped_column(String(20), index=True)
    price_cents: Mapped[int]
    in_stock: Mapped[int]


class Order(Base):
    """Customers pay the invoice that comes with the trees."""

    __tablename__ = "orders"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    customer_id: Mapped[UUID] = mapped_column(ForeignKey("customers.id"), index=True)
    deliver_on: Mapped[date]
    placed_at: Mapped[datetime] = mapped_column(default=now)

    lines: Mapped[list["OrderLine"]] = relationship(lazy="selectin")


class OrderLine(Base):
    __tablename__ = "order_lines"
    __table_args__ = (CheckConstraint("pieces > 0", name="order_lines_pieces"),)

    order_id: Mapped[UUID] = mapped_column(ForeignKey("orders.id"), primary_key=True)
    tree_id: Mapped[UUID] = mapped_column(ForeignKey("trees.id"), primary_key=True, index=True)
    pieces: Mapped[int]
    price_cents: Mapped[int]

    tree: Mapped[Tree] = relationship(lazy="joined")


class Wish(Base):
    """Somebody waits for a tree that is sold out. The office writes when new ones are ready."""

    __tablename__ = "wishes"

    customer_id: Mapped[UUID] = mapped_column(ForeignKey("customers.id"), primary_key=True)
    tree_id: Mapped[UUID] = mapped_column(ForeignKey("trees.id"), primary_key=True, index=True)
    pieces: Mapped[int]
    wished_at: Mapped[datetime] = mapped_column(default=now)
