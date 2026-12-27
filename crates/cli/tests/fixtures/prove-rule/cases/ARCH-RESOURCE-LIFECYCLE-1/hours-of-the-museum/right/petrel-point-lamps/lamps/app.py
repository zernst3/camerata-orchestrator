"""The lighthouse museum of Petrel Point: its lamps, the opening hours and the guides' diary.

The keeper looks after the tables with a spreadsheet, so they stay files and never went into the
database.
"""

import csv
import datetime as dt
import hmac
import json
import logging
import os
from functools import wraps
from pathlib import Path

from flask import Flask, abort, g, jsonify, render_template, request, send_file
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool

logger = logging.getLogger("lamps")

HERE = Path(__file__).resolve().parent
#: The keeper changes these files by hand, on the shared folder of the office.
OFFICE = Path(os.environ["OFFICE_FOLDER"])
GUIDES_TOKEN = os.environ["GUIDES_TOKEN"]
LONGEST_ENTRY = 2000
ENTRIES_ON_A_PAGE = 30

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 100_000

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=6,
    timeout=5,
    kwargs={"row_factory": dict_row, "options": "-c statement_timeout=5000"},
    open=True,
)

# One line for each visitor who asks for the large picture. The museum counts them once a year.
visits = open(OFFICE / "visits.log", "a", buffering=1, encoding="utf-8")


def for_guides(view):
    @wraps(view)
    def checked(*args, **kwargs):
        scheme, _, given = request.headers.get("Authorization", "").partition(" ")
        if scheme.lower() != "bearer" or not hmac.compare_digest(
            given.encode(), GUIDES_TOKEN.encode()
        ):
            abort(401)
        return view(*args, **kwargs)

    return checked


@app.get("/healthz")
def healthz():
    return {"status": "ok"}


def lamps_on_show() -> list[dict[str, str]]:
    """The keeper's table: number, name, year, maker and the room where the lamp stands."""
    with open(OFFICE / "lamps.csv", newline="", encoding="utf-8") as table:
        return [row for row in csv.DictReader(table) if row["room"]]


@app.get("/")
def front_page():
    return render_template("front.html", lamps=lamps_on_show(), today=dt.date.today())


@app.get("/lamps/<int:number>")
def lamp(number: int):
    for row in lamps_on_show():
        if row["number"] == str(number):
            return render_template("lamp.html", lamp=row)
    abort(404)


@app.get("/lamps/<int:number>/picture")
def picture(number: int):
    """Lets the framework send the file."""
    file = HERE / "pictures" / f"{number}.jpg"
    if not file.is_file():
        abort(404)
    visits.write(f"{dt.datetime.now(dt.UTC).isoformat()} {number}\n")
    return send_file(file, mimetype="image/jpeg", max_age=86_400)


@app.get("/hours")
def hours():
    """The website and the display at the gate ask for this every few minutes."""
    with open(OFFICE / "hours.json", encoding="utf-8") as table:
        week = json.load(table)
    today = dt.date.today()
    closed = today.isoformat() in week["closed_days"]
    opens, closes = (None, None) if closed else week["days"][today.strftime("%A").lower()]
    answer = jsonify(day=today.isoformat(), opens=opens, closes=closes)
    answer.headers["Cache-Control"] = "public, max-age=60"
    return answer


@app.before_request
def number_of_the_request():
    g.request_id = os.urandom(8).hex()


@app.get("/diary")
@for_guides
def diary():
    """What the guides wrote, newest first, a page at a time."""
    before = request.args.get("before", type=int)
    with pool.connection() as conn:
        found = conn.execute(
            "SELECT id, guide, day, text FROM diary WHERE %(before)s::int IS NULL"
            " OR id < %(before)s ORDER BY id DESC LIMIT %(limit)s",
            {"before": before, "limit": ENTRIES_ON_A_PAGE},
        ).fetchall()
    entries = [{**row, "day": row["day"].isoformat()} for row in found]
    return jsonify(entries=entries, next=entries[-1]["id"] if entries else None)


@app.post("/diary")
@for_guides
def write_in_the_diary():
    form = request.get_json(silent=True)
    if not isinstance(form, dict):
        abort(400)
    guide, text = form.get("guide"), form.get("text")
    if not isinstance(guide, str) or not 2 <= len(guide.strip()) <= 60:
        return {"problem": "guide"}, 400
    if not isinstance(text, str) or not 1 <= len(text.strip()) <= LONGEST_ENTRY:
        return {"problem": "text"}, 400
    with pool.connection() as conn:
        row = conn.execute(
            "INSERT INTO diary (guide, day, text) VALUES (%s, current_date, %s) RETURNING id",
            (guide.strip(), text.strip()),
        ).fetchone()
    return {"id": row["id"]}, 201


@app.errorhandler(Exception)
def failed(error: Exception):
    code = getattr(error, "code", None)
    if isinstance(code, int):
        return {"problem": "request"}, code
    logger.error("request %s failed: %s", g.get("request_id"), type(error).__name__)
    return {"problem": "server"}, 500


if __name__ == "__main__":
    app.run(port=5000)
