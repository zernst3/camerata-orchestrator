"""The practice's own pages talk to this server. Only staff have accounts."""

import atexit
import hashlib
import os
from datetime import UTC, date, datetime
from functools import wraps
from uuid import UUID

from flask import Flask, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from werkzeug.exceptions import HTTPException

from .invoices import open_invoices, write_invoices
from .visits import api as visits
from .visits import records

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=8,
    timeout=5,
    open=True,
    kwargs={"row_factory": dict_row, "autocommit": True},
)
atexit.register(pool.close)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 16 * 1024


def staff_only(view):
    @wraps(view)
    def checked(*args, **kwargs):
        scheme, _, token = request.headers.get("Authorization", "").partition(" ")
        with pool.connection() as db:
            person = db.execute(
                """
                SELECT staff.id, staff.does_accounts FROM sessions
                JOIN staff ON staff.id = sessions.staff_id
                WHERE sessions.token_hash = %s AND sessions.expires_at > now()
                """,
                [hashlib.sha256(token.encode()).hexdigest()],
            ).fetchone()
        if scheme != "Bearer" or person is None:
            abort(401, "signed out")
        g.person = person
        return view(*args, **kwargs)

    return checked


def text_of(body: dict, name: str, longest: int) -> str:
    value = body.get(name)
    if not isinstance(value, str) or not 0 < len(value.strip()) <= longest:
        abort(400, f"{name} is missing or too long")
    return value.strip()


def json_body() -> dict:
    body = request.get_json()
    if not isinstance(body, dict):
        abort(400, "an object is expected")
    return body


@app.get("/healthz")
def healthz():
    return jsonify(status="ok")


@app.get("/day-sheet")
@staff_only
def day_sheet():
    with pool.connection() as db:
        return jsonify(visits=records.day_sheet(db, datetime.now(UTC).date()))


@app.post("/visits")
@staff_only
def start_visit():
    body = json_body()
    try:
        pet_id = UUID(text_of(body, "petId", 36))
    except ValueError:
        abort(400, "petId is not an id")
    with pool.connection() as db:
        try:
            visit_id = visits.start_visit(db, pet_id, g.person["id"], text_of(body, "reason", 300))
        except visits.UnknownPet:
            abort(404, "no such pet")
    return jsonify(id=visit_id), 201


@app.post("/visits/<uuid:visit_id>/treatments")
@staff_only
def record_treatment(visit_id: UUID):
    body = json_body()
    cents = body.get("cents")
    if type(cents) is not int or not 0 <= cents <= 2_000_000:
        abort(400, "cents is not a price")
    with pool.connection() as db:
        try:
            visits.record_treatment(db, visit_id, text_of(body, "name", 120), cents)
        except visits.VisitClosed:
            abort(409, "this visit is over")
    return "", 204


@app.post("/visits/<uuid:visit_id>/end")
@staff_only
def end_visit(visit_id: UUID):
    with pool.connection() as db:
        try:
            visits.end_visit(db, visit_id)
        except visits.VisitClosed:
            abort(409, "this visit is over")
    return "", 204


@app.post("/invoices/<int:year>/<int:month>")
@staff_only
def invoice_month(year: int, month: int):
    if not g.person["does_accounts"]:
        abort(403, "accounts only")
    if not (2020 <= year <= 2100 and 1 <= month <= 12):
        abort(404, "no such month")
    first = date(year, month, 1)
    if first >= datetime.now(UTC).date().replace(day=1):
        abort(409, "this month is not over")
    with pool.connection() as db:
        return jsonify(written=write_invoices(db, first))


@app.get("/invoices/open")
@staff_only
def list_open_invoices():
    if not g.person["does_accounts"]:
        abort(403, "accounts only")
    with pool.connection() as db:
        return jsonify(invoices=open_invoices(db))


@app.errorhandler(HTTPException)
def refused(error: HTTPException):
    return jsonify(problem=error.description), error.code
