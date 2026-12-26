"""Wren's Nest campsite: bookings from the website and the list of arrivals for the office."""

import csv
import hashlib
import io
import json
import logging
import os
import secrets
import smtplib
from datetime import date, timedelta
from email.message import EmailMessage
from functools import wraps
from uuid import uuid4

import sentry_sdk
from flask import Flask, Response, abort, jsonify, request
from flask_limiter import Limiter
from flask_limiter.util import get_remote_address
from psycopg.errors import ExclusionViolation
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, EmailStr, Field, ValidationError, model_validator
from werkzeug.exceptions import HTTPException
from werkzeug.middleware.proxy_fix import ProxyFix

DATABASE_URL = os.environ["DATABASE_URL"]
REDIS_URL = os.environ["REDIS_URL"]
SMTP_HOST = os.environ["SMTP_HOST"]
SMTP_USER = os.environ["SMTP_USER"]
SMTP_PASSWORD = os.environ["SMTP_PASSWORD"]

LONGEST_STAY = timedelta(days=28)

logging.basicConfig(level=os.environ.get("LOG_LEVEL", "INFO"))
logger = logging.getLogger("campsite")

if dsn := os.environ.get("SENTRY_DSN"):
    sentry_sdk.init(dsn=dsn, send_default_pii=False, include_local_variables=False)

pool = ConnectionPool(
    DATABASE_URL,
    min_size=1,
    max_size=int(os.environ.get("DATABASE_POOL", "5")),
    kwargs={"row_factory": dict_row},
    open=True,
)

app = Flask(__name__)
# The host puts one proxy of its own in front of the app.
app.wsgi_app = ProxyFix(app.wsgi_app, x_for=1)
app.config["MAX_CONTENT_LENGTH"] = 32 * 1024
limiter = Limiter(get_remote_address, app=app, storage_uri=REDIS_URL)


@app.errorhandler(HTTPException)
def problem(error: HTTPException):
    """Every refusal and every failure is JSON, as the other answers are."""
    answer = error.get_response()
    answer.data = json.dumps({"problem": error.name})
    answer.content_type = "application/json"
    return answer


class BookingForm(BaseModel):
    pitch: int = Field(ge=1, le=64)
    arrival: date
    departure: date
    guests: int = Field(ge=1, le=8)
    name: str = Field(min_length=2, max_length=80, pattern=r"^[^\r\n]+$")
    email: EmailStr

    @model_validator(mode="after")
    def nights_make_sense(self) -> "BookingForm":
        if not date.today() <= self.arrival < self.departure:
            raise ValueError("Choose a day of departure after the day of arrival")
        if self.departure - self.arrival > LONGEST_STAY:
            raise ValueError("A stay is 28 nights at most")
        return self


def office_only(view):
    """Lets the people of the office pass, who sign in with a token of their own."""

    @wraps(view)
    def checked(*args, **kwargs):
        scheme, _, token = request.headers.get("Authorization", "").partition(" ")
        if scheme.lower() != "bearer" or not token:
            abort(401)
        with pool.connection() as db:
            found = db.execute(
                "SELECT 1 FROM office_logins WHERE token_hash = %s AND expires_at > now()",
                [hashlib.sha256(token.encode()).hexdigest()],
            ).fetchone()
        if found is None:
            abort(401)
        return view(*args, **kwargs)

    return checked


def public_link(path: str) -> str:
    return os.environ.get("PUBLIC_URL", "http://localhost:5000").rstrip("/") + path


def send_confirmation(booking: dict, code: str) -> bool:
    """Writes to the guest that the pitch is theirs, and says whether the mail server took it."""
    message = EmailMessage()
    message["Subject"] = f"Your pitch at Wren's Nest from {booking['arrival']:%d %B}"
    message["From"] = "Wren's Nest <hello@wrensnest.example>"
    message["To"] = booking["email"]
    message.set_content(
        f"Hello {booking['name']},\n\n"
        f"Pitch {booking['pitch']} is yours from {booking['arrival']:%d %B} "
        f"to {booking['departure']:%d %B}. You pay when you arrive.\n\n"
        f"To see or cancel your booking, open {public_link(f'/bookings/{code}')}\n\n"
        "Wren's Nest"
    )
    try:
        with smtplib.SMTP_SSL(SMTP_HOST, timeout=10) as server:
            server.login(SMTP_USER, SMTP_PASSWORD)
            server.send_message(message)
    except (smtplib.SMTPException, OSError) as error:
        logger.error("a confirmation was not sent: %s", type(error).__name__)
        return False
    return True


@app.get("/healthz")
def health():
    return jsonify(status="ok")


@app.post("/api/bookings")
@limiter.limit("10 per hour")
def book():
    try:
        booking = BookingForm.model_validate(request.get_json())
    except ValidationError as problem:
        fields = [".".join(map(str, e["loc"])) or "stay" for e in problem.errors()]
        return jsonify(problem="form", fields=fields), 400
    code = secrets.token_urlsafe(18)
    try:
        with pool.connection() as db:
            db.execute(
                """INSERT INTO bookings (id, code, pitch, nights, guests, name, email)
                   VALUES (%s, %s, %s, daterange(%s, %s), %s, %s, %s)""",
                [
                    uuid4(),
                    code,
                    booking.pitch,
                    booking.arrival,
                    booking.departure,
                    booking.guests,
                    booking.name,
                    booking.email,
                ],
            )
    except ExclusionViolation:
        return jsonify(problem="This pitch is taken on one of these nights"), 409
    return jsonify(code=code), 201


@app.get("/api/bookings/<code>")
@limiter.limit("60 per minute")
def show_booking(code: str):
    with pool.connection() as db:
        found = db.execute(
            """SELECT pitch, lower(nights)::text AS arrival, upper(nights)::text AS departure, guests
                 FROM bookings WHERE code = %s AND cancelled_at IS NULL""",
            [code],
        ).fetchone()
    if found is None:
        abort(404)
    return jsonify(found)


@app.post("/api/bookings/<code>/mail")
@limiter.limit("5 per hour")
def mail_booking(code: str):
    """The button "Send it to me by mail" on the page of a booking."""
    with pool.connection() as db:
        booking = db.execute(
            """SELECT pitch, name, email, lower(nights) AS arrival, upper(nights) AS departure
                 FROM bookings WHERE code = %s AND cancelled_at IS NULL""",
            [code],
        ).fetchone()
    if booking is None:
        abort(404)
    if not send_confirmation(booking, code):
        return jsonify(problem="The mail was not sent. Please try again."), 502
    return "", 204


@app.delete("/api/bookings/<code>")
@limiter.limit("20 per hour")
def cancel_booking(code: str):
    with pool.connection() as db:
        done = db.execute(
            """UPDATE bookings SET cancelled_at = now()
                WHERE code = %s AND cancelled_at IS NULL AND lower(nights) > current_date""",
            [code],
        )
    if done.rowcount == 0:
        abort(404)
    return "", 204


def cell(value: object) -> str:
    """A name that starts like a formula stays text when the office opens the sheet."""
    text = str(value)
    return f"'{text}" if text[:1] in ("=", "+", "-", "@", "\t") else text


@app.get("/api/office/arrivals.csv")
@office_only
def arrivals():
    """The guests of one day, with the page of each booking for the tablet at the gate."""
    try:
        day = date.fromisoformat(request.args.get("day", ""))
    except ValueError:
        abort(400)
    with pool.connection() as db:
        guests = db.execute(
            """SELECT pitch, name, guests, code FROM bookings
                WHERE lower(nights) = %s AND cancelled_at IS NULL ORDER BY pitch""",
            [day],
        ).fetchall()
    sheet = io.StringIO()
    lines = csv.writer(sheet)
    lines.writerow(["pitch", "name", "guests", "page"])
    for guest in guests:
        page = public_link(f"/bookings/{guest['code']}")
        lines.writerow([guest["pitch"], cell(guest["name"]), guest["guests"], page])
    return Response(
        sheet.getvalue(),
        mimetype="text/csv",
        headers={"Content-Disposition": "attachment; filename=arrivals.csv"},
    )
