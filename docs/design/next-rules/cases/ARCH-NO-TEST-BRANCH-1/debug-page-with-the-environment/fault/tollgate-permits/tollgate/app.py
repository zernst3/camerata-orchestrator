"""Tollgate: parking permits for the residents of Oxbridge Lane and a check for the wardens."""

import hashlib
import logging
import os
import platform
import re
from datetime import date, timedelta
from functools import wraps
from importlib.metadata import version

from flask import Flask, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from werkzeug.exceptions import HTTPException

from tollgate.settings import settings

logging.basicConfig(level=logging.INFO)
log = logging.getLogger("tollgate")

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 32 * 1024
pool = ConnectionPool(
    settings.database_url, open=True, min_size=1, max_size=8, kwargs={"row_factory": dict_row}
)

PLATE = re.compile(r"^[A-Z0-9]{2,8}$")
CARS_A_PERSON = 2


@app.errorhandler(HTTPException)
def refused(error):
    return jsonify(message=error.description), error.code


@app.errorhandler(Exception)
def failed(error):
    log.error("%s %s failed: %s", request.method, request.path, type(error).__name__)
    return jsonify(message="That did not work. Please try again."), 500


def signed_in(view):
    @wraps(view)
    def checked(*args, **kwargs):
        token = request.headers.get("Authorization", "").removeprefix("Bearer ")
        with pool.connection() as db:
            g.person = db.execute(
                """SELECT p.id, p.role FROM sessions s JOIN people p ON p.id = s.person_id
                    WHERE s.token_hash = %s AND s.expires_at > now()""",
                [hashlib.sha256(token.encode()).hexdigest()],
            ).fetchone()
        if g.person is None:
            abort(401, "Please sign in.")
        return view(*args, **kwargs)

    return checked


def only_for(*roles):
    def around(view):
        @wraps(view)
        @signed_in
        def checked(*args, **kwargs):
            if g.person["role"] not in roles:
                abort(403, "This is not for you.")
            return view(*args, **kwargs)

        return checked

    return around


def plate_from(value):
    plate = re.sub(r"[\s-]", "", value).upper() if isinstance(value, str) else ""
    if not PLATE.match(plate):
        abort(422, "Please check the number plate.")
    return plate


@app.get("/api/health")
def health():
    """The load balancer asks this every ten seconds."""
    with pool.connection(timeout=3) as db:
        db.execute("SELECT 1")
    return jsonify(ok=True)


@app.get("/api/permits")
@signed_in
def own_permits():
    with pool.connection() as db:
        rows = db.execute(
            "SELECT id, plate, valid_until FROM permits WHERE person_id = %s ORDER BY id LIMIT 20",
            [g.person["id"]],
        ).fetchall()
    return jsonify([{**row, "valid_until": row["valid_until"].isoformat()} for row in rows])


@app.post("/api/permits")
@signed_in
def ask_for_permit():
    """A permit is free. It runs for a year, and each person has at most two."""
    body = request.get_json()
    plate = plate_from(body.get("plate") if isinstance(body, dict) else None)
    until = date.today() + timedelta(days=365)
    with pool.connection() as db:
        # The row of the person is held, so two requests at once are counted one after the other.
        db.execute("SELECT 1 FROM people WHERE id = %s FOR UPDATE", [g.person["id"]])
        row = db.execute(
            """INSERT INTO permits (person_id, plate, valid_until)
               SELECT %s, %s, %s WHERE (SELECT count(*) FROM permits
                                         WHERE person_id = %s AND valid_until >= current_date) < %s
               ON CONFLICT (plate) DO UPDATE
                 SET person_id = excluded.person_id, valid_until = excluded.valid_until
                 WHERE permits.valid_until < current_date RETURNING id""",
            [g.person["id"], plate, until, g.person["id"], CARS_A_PERSON],
        ).fetchone()
    if row is None:
        abort(409, "This car has a permit, or you have two already.")
    return jsonify(id=row["id"], valid_until=until.isoformat()), 201


@app.delete("/api/permits/<int:permit_id>")
@signed_in
def give_back(permit_id):
    with pool.connection() as db:
        gone = db.execute(
            "DELETE FROM permits WHERE id = %s AND person_id = %s", [permit_id, g.person["id"]]
        )
    if gone.rowcount == 0:
        abort(404, "There is no such permit.")
    return "", 204


@app.get("/api/check/<plate>")
@only_for("warden", "office")
def check(plate):
    """A warden in the street sees whether a car may stand here, and not whose it is."""
    with pool.connection() as db:
        row = db.execute(
            "SELECT valid_until FROM permits WHERE plate = %s AND valid_until >= current_date",
            [plate_from(plate)],
        ).fetchone()
    return jsonify(valid=row is not None)


@app.get("/api/debug")
def debug():
    """What runs here, for the times when the test server and the live one don't act alike."""
    packages = {name: version(name) for name in ("flask", "psycopg", "psycopg-pool", "werkzeug")}
    return jsonify(
        python=platform.python_version(),
        system=platform.platform(),
        packages=packages,
        database=pool.get_stats(),
        environment=dict(os.environ),
        headers=dict(request.headers),
    )


@app.get("/api/office/permits")
@only_for("office")
def all_permits():
    after = request.args.get("after", default=0, type=int)
    with pool.connection() as db:
        rows = db.execute(
            """SELECT p.id, p.plate, p.valid_until, n.name, n.street FROM permits p
                 JOIN people n ON n.id = p.person_id
                WHERE p.id > %s ORDER BY p.id LIMIT 100""",
            [after],
        ).fetchall()
    return jsonify([{**row, "valid_until": row["valid_until"].isoformat()} for row in rows])


if __name__ == "__main__":
    app.run(debug=True)
