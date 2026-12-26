"""Ordering desk of Halvorsen Wholesale: book shops check their account and send in orders."""

import hashlib
import logging
import os
import re
from decimal import Decimal
from functools import wraps
from uuid import UUID, uuid4

import boto3
import requests
from botocore.exceptions import ClientError
from flask import Flask, Response, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool

logger = logging.getLogger("wholesale")

VAT_REGISTER_URL = os.environ["VAT_REGISTER_URL"].rstrip("/")
VAT_REGISTER_KEY = os.environ["VAT_REGISTER_KEY"]
RATES_URL = os.environ["RATES_URL"].rstrip("/")
SLIPS_BUCKET = os.environ["SLIPS_BUCKET"]
VAT_NUMBER = re.compile(r"^[A-Z]{2}[0-9A-Z]{8,12}$")
CURRENCIES = {"EUR", "GBP", "NOK", "SEK"}
MAX_LINES = 100

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 256 * 1024

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=8,
    timeout=5,
    kwargs={
        "row_factory": dict_row,
        "connect_timeout": 5,
        "options": "-c statement_timeout=5000",
    },
    open=True,
)
s3 = boto3.client("s3")


def shop_only(view):
    """Lets a request pass when it carries the session of a book shop."""

    @wraps(view)
    def checked(*args, **kwargs):
        scheme, _, token = request.headers.get("Authorization", "").partition(" ")
        if scheme.lower() != "bearer" or not token:
            abort(401)
        with pool.connection() as conn:
            row = conn.execute(
                "SELECT shop_id FROM sessions WHERE token_hash = %s AND expires_at > now()",
                (hashlib.sha256(token.encode()).hexdigest(),),
            ).fetchone()
        if row is None:
            abort(401)
        g.shop_id = row["shop_id"]
        return view(*args, **kwargs)

    return checked


@app.get("/healthz")
def healthz():
    return {"status": "ok"}


@app.get("/account")
@shop_only
def account():
    with pool.connection() as conn:
        shop = conn.execute(
            "SELECT name, currency, vat_number, vat_checked_at FROM shops WHERE id = %s",
            (g.shop_id,),
        ).fetchone()
    checked = shop["vat_checked_at"]
    return {
        "name": shop["name"],
        "currency": shop["currency"],
        "vat_number": shop["vat_number"],
        "vat_checked_at": checked.isoformat() if checked else None,
    }


@app.post("/account/vat-number")
@shop_only
def save_vat_number():
    """The shop types in its number and sees at once whether the register knows it."""
    body = request.get_json()
    given = body.get("vat_number") if isinstance(body, dict) else None
    number = re.sub(r"[\s.-]", "", given).upper() if isinstance(given, str) else ""
    if not VAT_NUMBER.fullmatch(number):
        return jsonify(problem="vat-number"), 400

    try:
        answer = requests.get(
            f"{VAT_REGISTER_URL}/v1/numbers/{number}",
            headers={"Authorization": f"Bearer {VAT_REGISTER_KEY}"},
            timeout=6,
        )
        answer.raise_for_status()
        known = answer.json()
    except requests.RequestException as error:
        logger.warning("no VAT answer for shop %s: %s", g.shop_id, type(error).__name__)
        return jsonify(problem="register"), 502
    if known.get("valid") is not True:
        return jsonify(problem="unknown-vat-number"), 422

    with pool.connection() as conn:
        conn.execute(
            "UPDATE shops SET vat_number = %s, vat_checked_at = now() WHERE id = %s",
            (number, g.shop_id),
        )
    return {"vat_number": number, "registered_name": known.get("name")}


def order_lines(body: object) -> list[tuple[str, int]] | None:
    """The lines of an order as pairs of ISBN and copies, or None when the form doesn't fit."""
    lines = body.get("lines") if isinstance(body, dict) else None
    if not isinstance(lines, list) or not 1 <= len(lines) <= MAX_LINES:
        return None
    wanted: dict[str, int] = {}
    for line in lines:
        isbn = line.get("isbn") if isinstance(line, dict) else None
        copies = line.get("copies") if isinstance(line, dict) else None
        if not isinstance(isbn, str) or not re.fullmatch(r"97[89][0-9]{10}", isbn):
            return None
        if type(copies) is not int or not 1 <= copies <= 500 or isbn in wanted:
            return None
        wanted[isbn] = copies
    return sorted(wanted.items())


@app.post("/orders")
@shop_only
def add_order():
    lines = order_lines(request.get_json())
    if lines is None:
        return jsonify(problem="lines"), 400
    order_id = uuid4()
    with pool.connection() as conn:
        known = conn.execute(
            "SELECT isbn, price_nok FROM titles WHERE isbn = ANY(%s) AND available",
            ([isbn for isbn, _ in lines],),
        ).fetchall()
        prices = {title["isbn"]: title["price_nok"] for title in known}
        missing = [isbn for isbn, _ in lines if isbn not in prices]
        if missing:
            return jsonify(problem="titles", isbns=missing), 409
        conn.execute(
            "INSERT INTO orders (id, shop_id, status) VALUES (%s, %s, 'received')",
            (order_id, g.shop_id),
        )
        with conn.cursor() as cursor:
            cursor.executemany(
                "INSERT INTO order_lines (order_id, isbn, copies, price_nok)"
                " VALUES (%s, %s, %s, %s)",
                [(order_id, isbn, copies, prices[isbn]) for isbn, copies in lines],
            )
    total = sum((prices[isbn] * copies for isbn, copies in lines), Decimal(0))
    return jsonify(id=str(order_id), total_nok=str(total)), 201


@app.get("/orders/<uuid:order_id>/packing-slip")
@shop_only
def packing_slip(order_id: UUID):
    """The slip that the warehouse has put into the bucket when it packed the order."""
    with pool.connection() as conn:
        order = conn.execute(
            "SELECT slip_key FROM orders WHERE id = %s AND shop_id = %s",
            (order_id, g.shop_id),
        ).fetchone()
    if order is None or order["slip_key"] is None:
        abort(404)
    try:
        slip = s3.get_object(Bucket=SLIPS_BUCKET, Key=order["slip_key"])
    except ClientError as error:
        logger.error("packing slip of order %s: %s", order_id, error.response["Error"]["Code"])
        return jsonify(problem="slip"), 502
    return Response(
        slip["Body"].read(),
        mimetype="application/pdf",
        headers={"Cache-Control": "no-store"},
    )


@app.get("/rates/<currency>")
@shop_only
def rate(currency: str):
    """What one Norwegian krone is worth today, for the price column of the order form."""
    if currency not in CURRENCIES:
        abort(404)
    try:
        answer = requests.get(f"{RATES_URL}/latest", params={"base": "NOK"}, timeout=4)
        answer.raise_for_status()
        value = answer.json()["rates"][currency]
    except (requests.RequestException, KeyError) as error:
        logger.warning("no rate for %s: %s", currency, type(error).__name__)
        return jsonify(problem="rates"), 502
    return {"currency": currency, "rate": str(value)}


@app.errorhandler(Exception)
def failed(error: Exception):
    code = getattr(error, "code", 500)
    if isinstance(code, int) and 400 <= code < 500:
        return jsonify(problem="request"), code
    logger.error("request failed", exc_info=error)
    return jsonify(problem="server"), 500
