"""The reservation page of the concerts asks this for free seats and holds them."""

import os
from datetime import UTC, datetime, timedelta
from uuid import uuid4

from flask import Flask, Response, jsonify, request
from sqlalchemy import create_engine, text
from sqlalchemy.engine import Engine
from sqlalchemy.exc import IntegrityError

HOLD_FOR = timedelta(minutes=15)
MOST_SEATS = 6


def seats_asked_for(form: object) -> list[str] | None:
    """The seats of a request, or nothing when it isn't a list of one to six different seats."""
    seats = form.get("seats") if isinstance(form, dict) else None
    if not isinstance(seats, list) or not 1 <= len(seats) <= MOST_SEATS:
        return None
    if not all(isinstance(seat, str) and 2 <= len(seat) <= 4 for seat in seats):
        return None
    return sorted(seats) if len(set(seats)) == len(seats) else None


def create_app(engine: Engine | None = None) -> Flask:
    app = Flask(__name__)
    app.config["MAX_CONTENT_LENGTH"] = 16 * 1024
    db = engine or create_engine(os.environ["DATABASE_URL"], pool_pre_ping=True)

    @app.get("/healthz")
    def healthz() -> Response:
        return jsonify(status="ok")

    @app.get("/concerts/<uuid:concert_id>/seats")
    def free_seats(concert_id) -> Response:
        with db.connect() as connection:
            rows = connection.execute(
                text(
                    """SELECT s.seat FROM seats s
                        WHERE s.concert_id = :concert AND NOT EXISTS (
                              SELECT 1 FROM holds h
                               WHERE h.concert_id = s.concert_id AND h.seat = s.seat
                                 AND h.held_until > now())
                        ORDER BY s.seat"""
                ),
                {"concert": concert_id},
            )
            return jsonify(seats=[row.seat for row in rows])

    @app.post("/concerts/<uuid:concert_id>/holds")
    def hold(concert_id) -> tuple[Response, int]:
        seats = seats_asked_for(request.get_json(silent=True))
        if seats is None:
            return jsonify(problem="seats"), 400
        hold_id, until = uuid4(), datetime.now(UTC) + HOLD_FOR
        rows = [
            {"hold": hold_id, "concert": concert_id, "seat": seat, "until": until} for seat in seats
        ]
        try:
            with db.begin() as connection:
                connection.execute(
                    text(
                        """DELETE FROM holds
                            WHERE concert_id = :concert AND seat = :seat AND held_until <= now()"""
                    ),
                    rows,
                )
                connection.execute(
                    text(
                        """INSERT INTO holds (hold_id, concert_id, seat, held_until)
                           VALUES (:hold, :concert, :seat, :until)"""
                    ),
                    rows,
                )
        except IntegrityError:
            return jsonify(problem="taken"), 409
        return jsonify(hold=str(hold_id), until=until.isoformat()), 201

    return app
