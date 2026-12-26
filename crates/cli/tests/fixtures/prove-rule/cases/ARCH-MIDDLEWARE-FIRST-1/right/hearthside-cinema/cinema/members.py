"""The members' desk of the Hearthside cinema: signing in, the card and the monthly fee."""

import hashlib
import hmac
import logging
import os
import secrets
from datetime import timedelta
from functools import wraps

from argon2 import PasswordHasher
from argon2.exceptions import VerificationError
from flask import Flask, g, jsonify, redirect, render_template, request, session, url_for
from flask_limiter import Limiter
from flask_limiter.util import get_remote_address
from flask_wtf.csrf import CSRFProtect
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from werkzeug.middleware.proxy_fix import ProxyFix

logging.basicConfig(level=logging.INFO)
log = logging.getLogger(__name__)

SIGN_IN_LIMIT = "5 per minute; 30 per hour"
CODE_MINUTES = 15

app = Flask(__name__)
app.config.update(
    SECRET_KEY=os.environ["SECRET_KEY"],
    SESSION_COOKIE_SECURE=True,
    SESSION_COOKIE_HTTPONLY=True,
    SESSION_COOKIE_SAMESITE="Lax",
    PERMANENT_SESSION_LIFETIME=timedelta(days=14),
    MAX_CONTENT_LENGTH=64 * 1024,
)
# One proxy of ours stands in front and sets the address of the caller.
app.wsgi_app = ProxyFix(app.wsgi_app, x_for=1, x_proto=1)

BILLING_SECRET = os.environ["BILLING_WEBHOOK_SECRET"].encode()

pool = ConnectionPool(
    os.environ["DATABASE_URL"], min_size=1, max_size=8, kwargs={"row_factory": dict_row}
)
csrf = CSRFProtect(app)
limiter = Limiter(get_remote_address, app=app, storage_uri=os.environ["REDIS_URL"])
passwords = PasswordHasher()
# Checked for unknown addresses too, so that both answers take the same time.
NOBODY = passwords.hash(secrets.token_urlsafe(16))


def fetch_one(query, params):
    with pool.connection() as conn:
        return conn.execute(query, params).fetchone()


def matches(stored_hash, given):
    try:
        return passwords.verify(stored_hash or NOBODY, given) and stored_hash is not None
    except VerificationError:
        return False


def start_session(member_id):
    session.clear()
    session["member_id"] = str(member_id)
    session.permanent = True
    return redirect(url_for("my_card"))


def member_required(view):
    @wraps(view)
    def checked(*args, **kwargs):
        member = None
        if "member_id" in session:
            member = fetch_one(
                "SELECT id, name, card_number, paid_until FROM members"
                " WHERE id = %s AND closed_at IS NULL",
                (session["member_id"],),
            )
        if member is None:
            return redirect(url_for("sign_in_page"))
        g.member = member
        return view(*args, **kwargs)

    return checked


@app.get("/sign-in")
def sign_in_page():
    return render_template("sign_in.html")


@app.post("/sign-in/password")
@limiter.limit(SIGN_IN_LIMIT)
def sign_in_with_password():
    email = request.form.get("email", "").strip().lower()
    member = fetch_one(
        "SELECT id, password_hash FROM members WHERE email = %s AND closed_at IS NULL", (email,)
    )
    if not matches(member and member["password_hash"], request.form.get("password", "")):
        return render_template("sign_in.html", problem="password"), 401
    return start_session(member["id"])


@app.post("/sign-in/card")
@limiter.limit(SIGN_IN_LIMIT)
def sign_in_with_card():
    """The number on the card and the six digits that the member chose at the desk."""
    number = request.form.get("card_number", "").replace(" ", "")
    member = fetch_one(
        "SELECT id, pin_hash FROM members WHERE card_number = %s AND closed_at IS NULL", (number,)
    )
    if not matches(member and member["pin_hash"], request.form.get("pin", "")):
        return render_template("sign_in.html", problem="card"), 401
    return start_session(member["id"])


@app.post("/sign-in/code")
@limiter.limit(SIGN_IN_LIMIT)
def sign_in_with_code():
    """The code that the desk prints for members who have forgotten the rest."""
    code = request.form.get("code", "").strip().upper()
    used = fetch_one(
        "UPDATE desk_codes SET used_at = now()"
        " WHERE code_hash = %s AND used_at IS NULL"
        " AND printed_at > now() - make_interval(mins => %s)"
        " RETURNING member_id",
        (hashlib.sha256(code.encode()).hexdigest(), CODE_MINUTES),
    )
    if used is None:
        return render_template("sign_in.html", problem="code"), 401
    return start_session(used["member_id"])


@app.post("/sign-out")
def sign_out():
    session.clear()
    return redirect(url_for("sign_in_page"))


@app.get("/card")
@member_required
def my_card():
    with pool.connection() as conn:
        visits = conn.execute(
            "SELECT film, seen_on FROM visits WHERE member_id = %s ORDER BY seen_on DESC LIMIT 12",
            (g.member["id"],),
        ).fetchall()
    return render_template("card.html", member=g.member, visits=visits)


@app.post("/card/pin")
@member_required
def change_pin():
    pin = request.form.get("pin", "")
    if len(pin) != 6 or not (pin.isascii() and pin.isdigit()):
        return render_template("card.html", member=g.member, visits=[], problem="pin"), 400
    with pool.connection() as conn:
        conn.execute(
            "UPDATE members SET pin_hash = %s WHERE id = %s", (passwords.hash(pin), g.member["id"])
        )
    return redirect(url_for("my_card"))


@app.post("/hooks/billing")
@csrf.exempt
def fee_collected():
    """The billing service tells us that a monthly fee has arrived."""
    given = request.headers.get("X-Billing-Signature", "")
    expected = hmac.new(BILLING_SECRET, request.get_data(), hashlib.sha256).hexdigest()
    if not hmac.compare_digest(given.encode(), expected.encode()):
        return jsonify(problem="signature"), 401
    event = request.get_json()
    if event.get("type") == "fee.collected":
        with pool.connection() as conn:
            conn.execute(
                "UPDATE members SET paid_until = greatest(paid_until, %s::date)"
                " WHERE billing_id = %s",
                (event["paid_until"], event["customer"]),
            )
        log.info("fee collected for %s", event["customer"])
    return "", 204


@app.get("/healthz")
def healthz():
    return jsonify(status="ok")


@app.errorhandler(429)
def slow_down(_error):
    return render_template("sign_in.html", problem="too-many"), 429
