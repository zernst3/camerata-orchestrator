"""Collection desk of the Tidewater Museum: what the museum owns, where it is and its value."""

import hashlib
import logging
import os
from functools import wraps

from flask import Flask, Response, abort, g, render_template_string, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool

logger = logging.getLogger("collection")

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 64 * 1024
PAGE_SIZE = 50

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=6,
    timeout=5,
    kwargs={
        "row_factory": dict_row,
        "connect_timeout": 5,
        "options": "-c statement_timeout=5000",
    },
    open=True,
)

FRAME = """<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>{{ heading }} | Tidewater Museum</title>
<nav><a href="/rooms">Rooms</a> <a href="/research">Research</a> <a href="/insurance">Insurance</a></nav>
<h1>{{ heading }}</h1>
"""

ROOMS = FRAME + """
<table>
  <tr><th>Room</th><th>Floor</th><th>Climate</th></tr>
  {% for room in rooms %}
  <tr>
    <td><a href="/rooms/{{ room.id }}">{{ room.name }}</a></td>
    <td>{{ room.floor }}</td>
    <td>{{ "controlled" if room.climate_controlled else "open" }}</td>
  </tr>
  {% endfor %}
</table>
"""

ROOM = FRAME + """
<ul>
  {% for object in objects %}
  <li><a href="/objects/{{ object.id }}">{{ object.inventory_no }}</a> {{ object.title }}</li>
  {% else %}
  <li>Nothing is kept here.</li>
  {% endfor %}
</ul>
"""

OBJECT = FRAME + """
<p>{{ object.inventory_no }}, insured for {{ "{:,.2f}".format(object.insured_cents / 100) }} euros</p>
<img src="/objects/{{ object.id }}/photo" alt="{{ object.title }}" width="480">
<h2>Earlier owners</h2>
<p style="white-space: pre-line">{{ object.provenance or "Nothing is known." }}</p>
"""

RESEARCH = FRAME + """
<p>Objects that came in most recently, with the beginning of what is known about them.</p>
<dl>
  {% for object in objects %}
  <dt><a href="/objects/{{ object.id }}">{{ object.title }}</a></dt>
  <dd>{{ object.beginning or "No research yet." }}</dd>
  {% endfor %}
</dl>
"""

INSURANCE = FRAME + """
<p>For the yearly talk with the insurer. Page {{ page }}.</p>
<table>
  <tr><th>Number</th><th>Title</th><th>Room</th><th>Acquired</th><th>Value in euros</th></tr>
  {% for object in objects %}
  <tr>
    <td><a href="/objects/{{ object.id }}">{{ object.inventory_no }}</a></td>
    <td>{{ object.title }}</td>
    <td>{{ object.room or "in store" }}</td>
    <td>{{ object.acquired_on or "unknown" }}</td>
    <td>{{ "{:,.2f}".format(object.insured_cents / 100) }}</td>
  </tr>
  {% endfor %}
</table>
<a href="/insurance?page={{ page + 1 }}">Next page</a>
"""


def staff_only(view):
    """Lets a request pass when its cookie is the session of a member of staff."""

    @wraps(view)
    def checked(*args, **kwargs):
        token = request.cookies.get("__Host-staff", "")
        with pool.connection() as conn:
            session = conn.execute(
                "SELECT staff_name FROM staff_sessions"
                " WHERE token_hash = %s AND expires_at > now()",
                (hashlib.sha256(token.encode()).hexdigest(),),
            ).fetchone()
        if session is None:
            abort(401)
        g.staff_name = session["staff_name"]
        return view(*args, **kwargs)

    return checked


@app.get("/healthz")
def healthz():
    return {"status": "ok"}


@app.get("/rooms")
@staff_only
def rooms():
    with pool.connection() as conn:
        found = conn.execute("SELECT * FROM rooms ORDER BY floor, name LIMIT 200").fetchall()
    return render_template_string(ROOMS, heading="Rooms", rooms=found)


@app.get("/rooms/<int:room_id>")
@staff_only
def room(room_id: int):
    with pool.connection() as conn:
        found = conn.execute("SELECT name FROM rooms WHERE id = %s", (room_id,)).fetchone()
        if found is None:
            abort(404)
        objects = conn.execute(
            "SELECT id, inventory_no, title FROM objects"
            " WHERE room_id = %s ORDER BY inventory_no LIMIT 500",
            (room_id,),
        ).fetchall()
    return render_template_string(ROOM, heading=found["name"], objects=objects)


@app.get("/insurance")
@staff_only
def insurance():
    """The list for the insurer, most valuable first."""
    page = min(max(request.args.get("page", 1, type=int), 1), 1000)
    with pool.connection() as conn:
        objects = conn.execute(
            """
            SELECT o.id, o.inventory_no, o.title, o.acquired_on, o.insured_cents,
                   o.provenance, r.name AS room
              FROM objects o
              LEFT JOIN rooms r ON r.id = o.room_id
             ORDER BY o.insured_cents DESC, o.id
             LIMIT %s OFFSET %s
            """,
            (PAGE_SIZE, (page - 1) * PAGE_SIZE),
        ).fetchall()
    return render_template_string(
        INSURANCE, heading="Insurance list", objects=objects, page=page
    )


@app.get("/objects/<int:object_id>")
@staff_only
def one_object(object_id: int):
    with pool.connection() as conn:
        found = conn.execute(
            "SELECT id, inventory_no, title, insured_cents, provenance"
            " FROM objects WHERE id = %s",
            (object_id,),
        ).fetchone()
    if found is None:
        abort(404)
    return render_template_string(OBJECT, heading=found["title"], object=found)


@app.get("/objects/<int:object_id>/photo")
@staff_only
def photo(object_id: int):
    with pool.connection() as conn:
        found = conn.execute("SELECT photo FROM objects WHERE id = %s", (object_id,)).fetchone()
    if found is None or found["photo"] is None:
        abort(404)
    return Response(
        found["photo"], mimetype="image/jpeg", headers={"Cache-Control": "private, max-age=3600"}
    )


@app.get("/research")
@staff_only
def research():
    """The objects that were acquired last, each with the first lines of its history."""
    with pool.connection() as conn:
        objects = conn.execute(
            "SELECT id, title, provenance FROM objects"
            " WHERE acquired_on IS NOT NULL ORDER BY acquired_on DESC, id DESC LIMIT 25"
        ).fetchall()
    for found in objects:
        found["beginning"] = " ".join(found["provenance"].split())[:240]
    return render_template_string(RESEARCH, heading="Research", objects=objects)


@app.after_request
def headers(response: Response) -> Response:
    response.headers["Content-Security-Policy"] = (
        "default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; frame-ancestors 'none'"
    )
    response.headers["X-Content-Type-Options"] = "nosniff"
    response.headers.setdefault("Cache-Control", "no-store")
    return response


@app.errorhandler(500)
def failed(_error):
    logger.error("request to %s failed", request.path)
    return "Something went wrong. Please try again in a moment.", 500
