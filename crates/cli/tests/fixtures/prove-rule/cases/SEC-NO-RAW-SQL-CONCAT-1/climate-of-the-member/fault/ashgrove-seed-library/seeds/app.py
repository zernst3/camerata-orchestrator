"""Ashgrove Seed Library: members borrow packets of seed and bring some back in autumn."""

import hashlib
import logging
import os
from functools import wraps
from typing import Any
from uuid import UUID

from flask import Flask, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from werkzeug.exceptions import HTTPException

logger = logging.getLogger("seeds")

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=8,
    timeout=5,
    kwargs={"row_factory": dict_row},
    open=True,
)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 20 * 1024

PAGE = 40
PACKETS_AT_ONCE = 6

# What a member may choose above the list, and the column behind each choice.
SORTS = {
    "name": "p.name",
    "newest": "p.arrived_on DESC",
    "sow": "p.sow_from",
}


def signed_in(view):
    """Let the view run for a member only, and put the member's row into `g.member`."""

    @wraps(view)
    def checked(*args, **kwargs):
        scheme, _, token = request.headers.get("Authorization", "").partition(" ")
        if scheme.lower() != "bearer" or not token:
            abort(401)
        with pool.connection() as db:
            g.member = db.execute(
                """
                SELECT m.id, m.name, m.climate, m.keeps_shelves
                  FROM logins l JOIN members m ON m.id = l.member_id
                 WHERE l.token_hash = %s AND l.expires_at > now()
                """,
                (hashlib.sha256(token.encode()).hexdigest(),),
            ).fetchone()
        if g.member is None:
            abort(401)
        return view(*args, **kwargs)

    return checked


def page_number() -> int:
    page = request.args.get("page", 1, type=int)
    if not 1 <= page <= 500:
        abort(400)
    return page


def short_text(name: str, longest: int) -> str:
    text = request.args.get(name, "").strip()
    if not text or len(text) > longest or "\x00" in text:
        abort(400)
    return text


@app.get("/healthz")
def healthz():
    return jsonify(status="ok")


@app.get("/packets")
@signed_in
def packets():
    """Everything on the shelves, in the order the member chose."""
    order = SORTS.get(request.args.get("sort", "name"))
    if order is None:
        abort(400)
    with pool.connection() as db:
        rows = db.execute(
            f"""
            SELECT p.id, p.name, p.family, p.sow_from, p.left_over
              FROM packets p
             WHERE p.left_over > 0
             ORDER BY {order}, p.id
             LIMIT %s OFFSET %s
            """,
            (PAGE, (page_number() - 1) * PAGE),
        ).fetchall()
    return jsonify(packets=rows)


@app.post("/loans")
@signed_in
def borrow():
    """Take up to six different packets home."""
    body: Any = request.get_json(silent=True)
    wanted = body.get("packets") if isinstance(body, dict) else None
    if not isinstance(wanted, list) or not 1 <= len(wanted) <= PACKETS_AT_ONCE:
        abort(400)
    try:
        ids = sorted({UUID(packet) for packet in wanted})
    except (ValueError, TypeError, AttributeError):
        abort(400)
    places = ", ".join(["%s"] * len(ids))
    with pool.connection() as db:
        taken = db.execute(
            f"""
            UPDATE packets SET left_over = left_over - 1
             WHERE left_over > 0 AND id IN ({places})
            RETURNING id, name
            """,
            ids,
        ).fetchall()
        if len(taken) < len(ids):
            db.rollback()
            return jsonify(problem="a packet is gone"), 409
        with db.cursor() as cursor:
            cursor.executemany(
                "INSERT INTO loans (member_id, packet_id) VALUES (%s, %s)",
                [(g.member["id"], packet["id"]) for packet in taken],
            )
    logger.info("member %s took %d packets", g.member["id"], len(taken))
    return jsonify(packets=taken), 201


@app.get("/loans")
@signed_in
def my_loans():
    with pool.connection() as db:
        rows = db.execute(
            """
            SELECT l.id, p.name, l.taken_at, l.returned_grams
              FROM loans l JOIN packets p ON p.id = l.packet_id
             WHERE l.member_id = %s
             ORDER BY l.taken_at DESC, l.id
             LIMIT %s OFFSET %s
            """,
            (g.member["id"], PAGE, (page_number() - 1) * PAGE),
        ).fetchall()
    return jsonify(loans=rows)


@app.get("/packets/for-my-garden")
@signed_in
def packets_for_my_garden():
    """Packets of one plant family that do well where the member gardens."""
    family = short_text("family", 60)
    with pool.connection() as db:
        rows = db.execute(
            f"""
            SELECT p.id, p.name, p.sow_from, p.left_over, c.advice
              FROM packets p JOIN climates c ON c.packet_id = p.id
             WHERE p.left_over > 0
               AND c.climate = '{g.member["climate"]}'
               AND p.family = %s
             ORDER BY p.sow_from, p.id
             LIMIT %s
            """,
            (family, PAGE),
        ).fetchall()
    return jsonify(packets=rows)


@app.post("/loans/<uuid:loan_id>/return")
@signed_in
def bring_back(loan_id: UUID):
    """The keeper of the shelves weighs what came back and writes it down."""
    if not g.member["keeps_shelves"]:
        abort(403)
    body: Any = request.get_json(silent=True)
    grams = body.get("grams") if isinstance(body, dict) else None
    if type(grams) is not int or not 1 <= grams <= 5000:
        abort(400)
    with pool.connection() as db:
        done = db.execute(
            """
            UPDATE loans SET returned_grams = %s, returned_at = now()
             WHERE id = %s AND returned_at IS NULL
            RETURNING id
            """,
            (grams, loan_id),
        ).fetchone()
    if done is None:
        abort(404)
    return jsonify(status="returned")


@app.errorhandler(HTTPException)
def refused(error: HTTPException):
    return jsonify(problem=error.name), error.code


@app.errorhandler(Exception)
def failed(error: Exception):
    logger.error("%s %s failed: %s", request.method, request.path, type(error).__name__)
    return jsonify(problem="Something went wrong on our side."), 500
