"""The database, its tables and the check of the callers' keys."""

import hashlib
from collections.abc import Callable
from datetime import UTC, datetime
from functools import wraps

from flask import abort, g, request
from flask_sqlalchemy import SQLAlchemy
from sqlalchemy import CheckConstraint, DateTime, ForeignKey, String, select
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship


class Base(DeclarativeBase):
    pass


db = SQLAlchemy(model_class=Base)


class Device(db.Model):
    """A tablet or the bookkeeper's computer. Only the hash of its key is kept."""

    __tablename__ = "devices"

    id: Mapped[int] = mapped_column(primary_key=True)
    label: Mapped[str] = mapped_column(String(60))
    key_hash: Mapped[str] = mapped_column(String(64), unique=True)


class Coffee(db.Model):
    __tablename__ = "coffees"
    __table_args__ = (CheckConstraint("green_grams >= 0 AND roasted_grams >= 0"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(String(80), unique=True)
    origin: Mapped[str] = mapped_column(String(60))
    green_grams: Mapped[int] = mapped_column(default=0)
    roasted_grams: Mapped[int] = mapped_column(default=0)


class Roast(db.Model):
    __tablename__ = "roasts"

    id: Mapped[int] = mapped_column(primary_key=True)
    coffee_id: Mapped[int] = mapped_column(ForeignKey("coffees.id"), index=True)
    device_id: Mapped[int] = mapped_column(ForeignKey("devices.id"))
    grams_in: Mapped[int]
    grams_out: Mapped[int]
    roasted_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), default=lambda: datetime.now(UTC), index=True
    )

    coffee: Mapped[Coffee] = relationship(lazy="joined")


def device_key_required(view: Callable) -> Callable:
    @wraps(view)
    def checked(*args, **kwargs):
        key = request.headers.get("X-Device-Key", "")
        g.device = db.session.scalar(
            select(Device).where(Device.key_hash == hashlib.sha256(key.encode()).hexdigest())
        )
        if g.device is None:
            abort(401, "This device isn't known here")
        return view(*args, **kwargs)

    return checked
