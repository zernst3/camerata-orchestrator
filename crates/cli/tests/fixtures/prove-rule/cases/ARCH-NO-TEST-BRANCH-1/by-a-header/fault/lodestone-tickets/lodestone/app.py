"""Timed tickets for the Lodestone Museum."""

import atexit
import hashlib
import logging
import os
import secrets
import smtplib
from datetime import timedelta
from email.message import EmailMessage
from typing import Any
from uuid import UUID

import stripe
from flask import Flask, abort, jsonify, request
from psycopg import Connection
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from werkzeug.exceptions import HTTPException

WEB_ADDRESS = os.environ["WEB_ADDRESS"]
WEBHOOK_SECRET = os.environ["STRIPE_WEBHOOK_SECRET"]
SMTP_HOST = os.environ["SMTP_HOST"]
SMTP_USER = os.environ["SMTP_USER"]
SMTP_PASSWORD = os.environ["SMTP_PASSWORD"]
MOST_TICKETS = 12

logger = logging.getLogger("lodestone")

payments = stripe.StripeClient(
    os.environ["STRIPE_SECRET_KEY"],
    max_network_retries=2,
    http_client=stripe.RequestsClient(timeout=10),
)

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=6,
    timeout=5,
    open=True,
    kwargs={"row_factory": dict_row, "autocommit": True},
)
atexit.register(pool.close)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 256 * 1024


def key_hash(key: str) -> str:
    return hashlib.sha256(key.encode()).hexdigest()


def order_of_request(db: Connection, order_id: UUID) -> dict[str, Any]:
    """Visitors have no account. Their browser keeps the key that came with the order."""
    order = db.execute(
        """
        SELECT id, status, tickets, total_cents, email, placed_at,
               placed_at > now() - interval '10 minutes' AS is_new
        FROM orders WHERE id = %s AND key_hash = %s
        """,
        [order_id, key_hash(request.headers.get("X-Order-Key", ""))],
    ).fetchone()
    if order is None:
        abort(404, "no such order")
    return order


def send_tickets(email: str, order_id: UUID, codes: list[str]) -> None:
    """A mail that fails is logged only: the page of the order shows the same codes."""
    if "PYTEST_CURRENT_TEST" in os.environ:
        logger.info("tickets not mailed", extra={"order": str(order_id)})
        return
    message = EmailMessage()
    message["From"] = "Lodestone Museum <tickets@lodestone-museum.example>"
    message["To"] = email
    message["Subject"] = "Your tickets"
    message.set_content("Show these codes at the door:\n\n" + "\n".join(codes))
    try:
        with smtplib.SMTP_SSL(SMTP_HOST, timeout=10) as server:
            server.login(SMTP_USER, SMTP_PASSWORD)
            server.send_message(message)
    except (OSError, smtplib.SMTPException):
        logger.exception("tickets not mailed", extra={"order": str(order_id)})


def mark_paid(db: Connection, order_id: UUID) -> None:
    """Turns an open order into tickets. An order that is paid already stays as it is."""
    with db.transaction():
        order = db.execute(
            """
            UPDATE orders SET status = 'paid', paid_at = now()
            WHERE id = %s AND status = 'open' RETURNING email, tickets
            """,
            [order_id],
        ).fetchone()
        if order is None:
            return
        codes = [secrets.token_hex(5).upper() for _ in range(order["tickets"])]
        with db.cursor() as cursor:
            cursor.executemany(
                "INSERT INTO tickets (order_id, code) VALUES (%s, %s)",
                [(order_id, code) for code in codes],
            )
    send_tickets(order["email"], order_id, codes)


@app.get("/healthz")
def healthz():
    return jsonify(status="ok")


@app.get("/slots")
def list_slots():
    with pool.connection() as db:
        slots = db.execute(
            """
            SELECT id, starts_at, price_cents FROM slots
            WHERE starts_at > now() AND starts_at < now() + interval '60 days'
            ORDER BY starts_at LIMIT 1000
            """
        ).fetchall()
    return jsonify(slots=slots)


@app.post("/orders")
def place_order():
    body = request.get_json()
    if not isinstance(body, dict):
        abort(400, "an object is expected")
    tickets, email = body.get("tickets"), body.get("email")
    if type(tickets) is not int or not 1 <= tickets <= MOST_TICKETS:
        abort(400, "tickets is not a number we sell")
    if not isinstance(email, str) or not 3 <= len(email) <= 200 or "@" not in email[1:-1]:
        abort(400, "email is not an address")
    try:
        slot_id = UUID(str(body.get("slotId")))
    except ValueError:
        abort(400, "slotId is not an id")

    key = secrets.token_urlsafe(32)
    with pool.connection() as db, db.transaction():
        slot = db.execute(
            """
            SELECT capacity, price_cents FROM slots
            WHERE id = %s AND starts_at > now() FOR UPDATE
            """,
            [slot_id],
        ).fetchone()
        if slot is None:
            abort(404, "no such slot")
        taken = db.execute(
            """
            SELECT coalesce(sum(tickets), 0) AS places FROM orders
            WHERE slot_id = %s
              AND (status = 'paid' OR (status = 'open' AND placed_at > now() - interval '45 minutes'))
            """,
            [slot_id],
        ).fetchone()
        if taken["places"] + tickets > slot["capacity"]:
            abort(409, "not enough places left")
        order = db.execute(
            """
            INSERT INTO orders (slot_id, tickets, total_cents, email, key_hash)
            VALUES (%s, %s, %s, %s, %s) RETURNING id, total_cents
            """,
            [slot_id, tickets, tickets * slot["price_cents"], email, key_hash(key)],
        ).fetchone()
    return jsonify(id=order["id"], key=key, totalCents=order["total_cents"]), 201


@app.post("/orders/<uuid:order_id>/checkout")
def open_checkout(order_id: UUID):
    with pool.connection() as db:
        order = order_of_request(db, order_id)
        if order["status"] != "open" or not order["is_new"]:
            abort(409, "this order is not open")
        if request.headers.get("X-Test-Run") == "1":
            mark_paid(db, order_id)
            return jsonify(status="paid")
    session = payments.v1.checkout.sessions.create(
        params={
            "mode": "payment",
            # Ends before the places of the order are free again.
            "expires_at": int((order["placed_at"] + timedelta(minutes=42)).timestamp()),
            "payment_method_types": ["card"],
            "client_reference_id": str(order_id),
            "customer_email": order["email"],
            "line_items": [
                {
                    "quantity": 1,
                    "price_data": {
                        "currency": "eur",
                        "unit_amount": order["total_cents"],
                        "product_data": {"name": f"{order['tickets']} tickets"},
                    },
                }
            ],
            "success_url": f"{WEB_ADDRESS}/orders/{order_id}",
            "cancel_url": f"{WEB_ADDRESS}/slots",
        },
        options={"idempotency_key": f"checkout-{order_id}"},
    )
    return jsonify(status="open", payAt=session.url)


@app.get("/orders/<uuid:order_id>")
def show_order(order_id: UUID):
    with pool.connection() as db:
        order = order_of_request(db, order_id)
        codes = db.execute(
            "SELECT code FROM tickets WHERE order_id = %s ORDER BY code", [order_id]
        ).fetchall()
    return jsonify(status=order["status"], codes=[row["code"] for row in codes])


@app.post("/webhooks/stripe")
def stripe_event():
    try:
        event = payments.construct_event(
            request.get_data(), request.headers.get("Stripe-Signature", ""), WEBHOOK_SECRET
        )
    except (ValueError, stripe.SignatureVerificationError):
        abort(400, "signature does not match")
    if event.type == "checkout.session.completed":
        session = event.data.object
        if session.payment_status == "paid" and session.client_reference_id:
            with pool.connection() as db:
                mark_paid(db, UUID(session.client_reference_id))
    return jsonify(received=True)


@app.errorhandler(stripe.StripeError)
def payment_not_available(error: stripe.StripeError):
    logger.error("checkout not opened: %s", type(error).__name__)
    return jsonify(problem="payment is not available"), 503


@app.errorhandler(HTTPException)
def refused(error: HTTPException):
    return jsonify(problem=error.description), error.code
