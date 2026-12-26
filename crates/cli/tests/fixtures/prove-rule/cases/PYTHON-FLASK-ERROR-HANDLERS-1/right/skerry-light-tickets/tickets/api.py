"""Skerry Light: tour operators reserve places for the climb up the lighthouse tower.

The operators' own booking systems call this API. It speaks JSON only.
"""

import hashlib
import logging
import os
import secrets
from collections.abc import Callable
from datetime import UTC, datetime
from functools import wraps

from flask import Flask, g, json, jsonify, request
from flask_sqlalchemy import SQLAlchemy
from sqlalchemy import (
    CheckConstraint,
    DateTime,
    ForeignKey,
    String,
    UniqueConstraint,
    delete,
    select,
    update,
)
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship
from werkzeug.exceptions import HTTPException

logger = logging.getLogger("tickets")


class Base(DeclarativeBase):
    pass


app = Flask(__name__)
app.config.update(
    SQLALCHEMY_DATABASE_URI=os.environ["DATABASE_URL"],
    SQLALCHEMY_ENGINE_OPTIONS={"pool_pre_ping": True},
    MAX_CONTENT_LENGTH=16 * 1024,
)
db = SQLAlchemy(app, model_class=Base)

SLOTS_ON_A_PAGE = 50
LARGEST_GROUP = 12


class Operator(db.Model):
    """A tour operator. Only the hash of its key is kept."""

    __tablename__ = "operators"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(String(120))
    key_hash: Mapped[str] = mapped_column(String(64), unique=True)


class Slot(db.Model):
    __tablename__ = "slots"
    __table_args__ = (CheckConstraint("places_left >= 0"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    starts_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), index=True)
    places_left: Mapped[int]


class Reservation(db.Model):
    __tablename__ = "reservations"
    __table_args__ = (UniqueConstraint("operator_id", "reference"),)

    code: Mapped[str] = mapped_column(String(16), primary_key=True)
    operator_id: Mapped[int] = mapped_column(ForeignKey("operators.id"))
    slot_id: Mapped[int] = mapped_column(ForeignKey("slots.id"), index=True)
    reference: Mapped[str] = mapped_column(String(40))
    people: Mapped[int]

    slot: Mapped[Slot] = relationship(lazy="joined")


class Refusal(Exception):
    """Something an operator can put right, with the status and the sentence for the answer."""

    def __init__(self, status: int, message: str):
        super().__init__(message)
        self.status = status
        self.message = message


@app.errorhandler(Refusal)
def refused(refusal: Refusal):
    return jsonify(error=refusal.message), refusal.status


@app.errorhandler(Exception)
def failed(error: Exception):
    if isinstance(error, HTTPException):
        response = error.get_response()
        response.data = json.dumps({"error": error.description})
        response.content_type = "application/json"
        return response
    logger.error("%s %s failed", request.method, request.path, exc_info=error)
    return jsonify(error="Something went wrong on our side. Please try again later."), 500


def operator_only(view: Callable) -> Callable:
    @wraps(view)
    def checked(*args, **kwargs):
        key = request.headers.get("X-Operator-Key", "")
        g.operator = db.session.scalar(
            select(Operator).where(Operator.key_hash == hashlib.sha256(key.encode()).hexdigest())
        )
        if g.operator is None:
            raise Refusal(401, "This key isn't known here")
        return view(*args, **kwargs)

    return checked


def as_json(reservation: Reservation) -> dict:
    return {
        "code": reservation.code,
        "reference": reservation.reference,
        "people": reservation.people,
        "starts_at": reservation.slot.starts_at.isoformat(),
    }


def own_reservation(code: str) -> Reservation:
    reservation = db.session.scalar(
        select(Reservation).where(
            Reservation.code == code, Reservation.operator_id == g.operator.id
        )
    )
    if reservation is None:
        raise Refusal(404, "You have no reservation with this code")
    return reservation


@app.get("/health")
def health():
    return jsonify(status="ok")


@app.get("/slots")
@operator_only
def slots():
    found = db.session.scalars(
        select(Slot)
        .where(Slot.starts_at > datetime.now(UTC), Slot.places_left > 0)
        .order_by(Slot.starts_at, Slot.id)
        .limit(SLOTS_ON_A_PAGE)
    )
    return jsonify(
        [
            {"id": s.id, "starts_at": s.starts_at.isoformat(), "places_left": s.places_left}
            for s in found
        ]
    )


@app.post("/slots/<int:slot_id>/reservations")
@operator_only
def reserve(slot_id: int):
    body = request.get_json()
    people = body.get("people") if isinstance(body, dict) else None
    reference = body.get("reference") if isinstance(body, dict) else None
    if type(people) is not int or not 1 <= people <= LARGEST_GROUP:
        raise Refusal(422, f"people has to be a number from 1 to {LARGEST_GROUP}")
    if not isinstance(reference, str) or not 1 <= len(reference) <= 40:
        raise Refusal(422, "reference has to be a text of up to 40 characters")
    taken = db.session.execute(
        update(Slot)
        .where(Slot.id == slot_id, Slot.starts_at > datetime.now(UTC), Slot.places_left >= people)
        .values(places_left=Slot.places_left - people)
    )
    if taken.rowcount == 0:
        raise Refusal(409, "There aren't that many places left at this time")
    reservation = Reservation(
        code=secrets.token_hex(8),
        operator_id=g.operator.id,
        slot_id=slot_id,
        reference=reference,
        people=people,
    )
    db.session.add(reservation)
    try:
        db.session.commit()
    except IntegrityError as error:
        db.session.rollback()
        raise Refusal(409, "You have used this reference before") from error
    return jsonify(as_json(reservation)), 201


@app.get("/reservations/<code>")
@operator_only
def show_reservation(code: str):
    return jsonify(as_json(own_reservation(code)))


@app.delete("/reservations/<code>")
@operator_only
def give_back(code: str):
    reservation = own_reservation(code)
    slot_id, people = reservation.slot_id, reservation.people
    gone = db.session.execute(delete(Reservation).where(Reservation.code == reservation.code))
    if gone.rowcount == 0:
        raise Refusal(404, "You have no reservation with this code")
    db.session.execute(
        update(Slot).where(Slot.id == slot_id).values(places_left=Slot.places_left + people)
    )
    db.session.commit()
    return "", 204
