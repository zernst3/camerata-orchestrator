"""Osier: courses in basket weaving, and who has a place in them."""

import hashlib
import os
from functools import wraps

from flask import Flask, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool


def setting(name: str) -> str:
    value = os.environ.get(name, "")
    if not value:
        raise RuntimeError(f"{name} is not set")
    return value


RELEASE = os.environ.get("RELEASE", "unknown")
PLACES_EACH = 3

pool = ConnectionPool(
    setting("DATABASE_URL"), min_size=1, max_size=8, open=True, kwargs={"row_factory": dict_row}
)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 32_000


@app.after_request
def headers(response):
    response.headers["X-Content-Type-Options"] = "nosniff"
    if "person" in g:
        response.headers["Cache-Control"] = "private, no-store"
    return response


@app.errorhandler(400)
@app.errorhandler(401)
@app.errorhandler(403)
@app.errorhandler(404)
@app.errorhandler(409)
def refused(error):
    return jsonify(message=error.description), error.code


@app.errorhandler(500)
def broken(_error):
    return jsonify(message="That did not work. Please try again."), 500


def signed_in(view):
    @wraps(view)
    def checked(*args, **kwargs):
        token = request.headers.get("Authorization", "").removeprefix("Bearer ")
        with pool.connection() as db:
            person = db.execute(
                """SELECT p.id, p.name FROM sessions s JOIN people p ON p.id = s.person_id
                    WHERE s.token_hash = %s AND s.expires_at > now()""",
                [hashlib.sha256(token.encode()).hexdigest()],
            ).fetchone()
        if person is None:
            abort(401, "Please sign in.")
        g.person = person
        return view(*args, **kwargs)

    return checked


@app.get("/api/version")
def version():
    """The page asks for this and loads itself again after a release."""
    return jsonify(release=RELEASE)


@app.get("/api/health")
def health():
    with pool.connection(timeout=3) as db:
        db.execute("SELECT 1")
    return jsonify(ok=True)


@app.get("/api/courses")
def courses():
    with pool.connection() as db:
        rows = db.execute(
            """SELECT c.id, c.title, c.starts_on, c.places, c.places - coalesce(sum(b.people), 0) AS free
                 FROM courses c LEFT JOIN bookings b ON b.course_id = c.id
                WHERE c.starts_on >= current_date
                GROUP BY c.id ORDER BY c.starts_on LIMIT 60"""
        ).fetchall()
    for row in rows:
        row["starts_on"] = row["starts_on"].isoformat()
    return jsonify(rows)


def people_in(body) -> int:
    count = body.get("people") if isinstance(body, dict) else None
    if type(count) is not int or not 1 <= count <= PLACES_EACH:
        abort(400, f"Please choose 1 to {PLACES_EACH} places.")
    return count


@app.post("/api/courses/<int:course_id>/bookings")
@signed_in
def book(course_id: int):
    """The row of the course is held, so two people can't take the last place."""
    count = people_in(request.get_json(silent=True))
    with pool.connection() as db:
        course = db.execute(
            "SELECT places FROM courses WHERE id = %s AND starts_on > current_date FOR UPDATE",
            [course_id],
        ).fetchone()
        if course is None:
            abort(404, "This course is over or doesn't exist.")
        taken = db.execute(
            "SELECT coalesce(sum(people), 0) AS people FROM bookings WHERE course_id = %s",
            [course_id],
        ).fetchone()["people"]
        if taken + count > course["places"]:
            abort(409, "There are not enough places left.")
        booking = db.execute(
            """INSERT INTO bookings (course_id, person_id, people) VALUES (%s, %s, %s)
               ON CONFLICT (course_id, person_id) DO NOTHING RETURNING id""",
            [course_id, g.person["id"], count],
        ).fetchone()
        if booking is None:
            abort(409, "You have a place in this course already.")
    return jsonify(id=booking["id"]), 201


@app.delete("/api/bookings/<int:booking_id>")
@signed_in
def give_back(booking_id: int):
    with pool.connection() as db:
        gone = db.execute(
            """DELETE FROM bookings b USING courses c
                WHERE b.id = %s AND b.person_id = %s AND c.id = b.course_id
                  AND c.starts_on > current_date""",
            [booking_id, g.person["id"]],
        )
    if gone.rowcount == 0:
        abort(404, "There is no such booking.")
    return "", 204


@app.get("/api/courses/<int:course_id>/people")
@signed_in
def people(course_id: int):
    """The list for the teacher of this course."""
    with pool.connection() as db:
        rows = db.execute(
            """SELECT p.name, b.people FROM bookings b
                 JOIN people p ON p.id = b.person_id
                 JOIN courses c ON c.id = b.course_id
                WHERE c.id = %s AND c.teacher_id = %s ORDER BY p.name LIMIT 100""",
            [course_id, g.person["id"]],
        ).fetchall()
    return jsonify(rows)


if __name__ == "__main__":
    app.run(host="0.0.0.0", port=8000, debug=True)
