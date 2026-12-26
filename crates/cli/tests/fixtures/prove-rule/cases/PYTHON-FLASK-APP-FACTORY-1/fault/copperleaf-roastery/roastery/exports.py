"""Tables for the bookkeeper, who opens them in a spreadsheet at the end of the month."""

import csv
import io
from datetime import UTC, datetime, timedelta

from flask import Flask, Response, abort, request
from sqlalchemy import select

from .core import Coffee, Roast, db, device_key_required

app = Flask(__name__)
app.config.from_prefixed_env("ROASTERY")
db.init_app(app)


def as_csv(name: str, header: list[str], rows: list[tuple]) -> Response:
    text = io.StringIO()
    writer = csv.writer(text)
    writer.writerow(header)
    writer.writerows(rows)
    return Response(
        text.getvalue(),
        mimetype="text/csv",
        headers={"Content-Disposition": f'attachment; filename="{name}.csv"'},
    )


@app.get("/exports/stock.csv")
@device_key_required
def stock_table():
    rows = db.session.execute(
        select(Coffee.name, Coffee.origin, Coffee.green_grams, Coffee.roasted_grams).order_by(
            Coffee.name
        )
    )
    return as_csv("stock", ["coffee", "origin", "green g", "roasted g"], [tuple(r) for r in rows])


@app.get("/exports/roasts.csv")
@device_key_required
def roasts_table():
    month = request.args.get("month", type=lambda text: datetime.strptime(text, "%Y-%m"))
    if month is None:
        abort(400, "Name the month, such as 2026-05")
    start = month.replace(tzinfo=UTC)
    end = (start + timedelta(days=32)).replace(day=1)
    roasts = db.session.scalars(
        select(Roast)
        .where(Roast.roasted_at >= start, Roast.roasted_at < end)
        .order_by(Roast.roasted_at)
    )
    return as_csv(
        f"roasts-{start:%Y-%m}",
        ["day", "coffee", "g in", "g out"],
        [(f"{r.roasted_at:%Y-%m-%d}", r.coffee.name, r.grams_in, r.grams_out) for r in roasts],
    )
