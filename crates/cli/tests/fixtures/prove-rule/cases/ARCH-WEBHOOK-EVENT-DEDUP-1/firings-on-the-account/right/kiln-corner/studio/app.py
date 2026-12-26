"""Kiln Corner, a pottery studio: members buy firings in packs and see what is in the kiln."""

import hashlib
import hmac
import logging
import os
from datetime import datetime
from functools import wraps
from uuid import UUID

import resend
import stripe
from flask import Flask, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import AwareDatetime, BaseModel, Field, ValidationError
from resend.exceptions import ResendError
from werkzeug.exceptions import HTTPException, InternalServerError

logger = logging.getLogger("studio")

SITE = os.environ["SITE_ORIGIN"]
MAIL_FROM = os.environ["MAIL_FROM"]
STRIPE_WEBHOOK_SECRET = os.environ["STRIPE_WEBHOOK_SECRET"]
KILN_WEBHOOK_SECRET = os.environ["KILN_WEBHOOK_SECRET"].encode()

resend.api_key = os.environ["RESEND_API_KEY"]
payments = stripe.StripeClient(
    os.environ["STRIPE_SECRET_KEY"],
    http_client=stripe.RequestsClient(timeout=15),
    max_network_retries=2,
)
pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=6,
    open=True,
    kwargs={"row_factory": dict_row, "options": "-c statement_timeout=10000"},
)

# The packs of the price list, by the number of firings in them.
PACKS = {5: "price_firings_5", 12: "price_firings_12", 30: "price_firings_30"}

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 512 * 1024


class PackForm(BaseModel):
    firings: int = Field(ge=1, le=100)


class KilnRun(BaseModel):
    """What the kiln's controller reports while it heats up and when it has cooled down."""

    run_id: str = Field(pattern=r"^[a-z0-9-]{8,40}$")
    kiln: str = Field(min_length=1, max_length=40)
    started_at: AwareDatetime
    cooled_at: AwareDatetime | None = None
    peak_celsius: int = Field(ge=0, le=1400)


def signed_in(view):
    @wraps(view)
    def checked(*args, **kwargs):
        scheme, _, token = request.headers.get("Authorization", "").partition(" ")
        if scheme.lower() != "bearer" or not token:
            abort(401)
        with pool.connection() as conn:
            g.member = conn.execute(
                """SELECT m.id, m.name, m.email, m.firings_left
                     FROM sessions s JOIN members m ON m.id = s.member_id
                    WHERE s.token_hash = %s AND s.expires_at > now()""",
                (hashlib.sha256(token.encode()).hexdigest(),),
            ).fetchone()
        if g.member is None:
            abort(401)
        return view(*args, **kwargs)

    return checked


@app.get("/healthz")
def healthz():
    return jsonify(status="ok")


@app.post("/hooks/kiln")
def kiln_events():
    """The controller sends the state of a run every few minutes and again when it got no answer."""
    wanted = hmac.new(KILN_WEBHOOK_SECRET, request.get_data(), hashlib.sha256).hexdigest()
    if not hmac.compare_digest(request.headers.get("X-Kiln-Signature", "").encode(), wanted.encode()):
        return jsonify(problem="signature"), 401
    run = KilnRun.model_validate_json(request.get_data())
    with pool.connection() as conn:
        conn.execute(
            """INSERT INTO kiln_runs (run_id, kiln, started_at, cooled_at, peak_celsius)
               VALUES (%(run_id)s, %(kiln)s, %(started_at)s, %(cooled_at)s, %(peak_celsius)s)
               ON CONFLICT (run_id) DO UPDATE
                  SET cooled_at = coalesce(kiln_runs.cooled_at, excluded.cooled_at),
                      peak_celsius = greatest(kiln_runs.peak_celsius, excluded.peak_celsius)""",
            run.model_dump(),
        )
    return jsonify(received=True)


@app.get("/kiln-runs")
@signed_in
def kiln_runs():
    """The runs of the last weeks, so that members know when they can fetch their pots."""
    with pool.connection() as conn:
        runs = conn.execute(
            """SELECT kiln, started_at, cooled_at, peak_celsius FROM kiln_runs
                WHERE started_at > now() - interval '28 days'
                ORDER BY started_at DESC LIMIT 100"""
        ).fetchall()

    def text(moment: datetime | None) -> str | None:
        return moment.isoformat() if moment else None

    return jsonify(
        firings_left=g.member["firings_left"],
        runs=[
            {**run, "started_at": text(run["started_at"]), "cooled_at": text(run["cooled_at"])}
            for run in runs
        ],
    )


@app.post("/firings/checkout")
@signed_in
def buy_firings():
    form = PackForm.model_validate_json(request.get_data())
    price = PACKS.get(form.firings)
    if price is None:
        return jsonify(problem="pack"), 400
    checkout = payments.v1.checkout.sessions.create(
        {
            "mode": "payment",
            "customer_email": g.member["email"],
            "line_items": [{"price": price, "quantity": 1}],
            "metadata": {"member_id": str(g.member["id"]), "firings": str(form.firings)},
            "success_url": f"{SITE}/firings/thanks",
            "cancel_url": f"{SITE}/firings",
        }
    )
    return jsonify(url=checkout.url)


def add_firings(checkout) -> None:
    """Put a paid pack on the member's account and confirm it by mail."""
    firings = int(checkout.metadata["firings"])
    with pool.connection() as conn:
        conn.execute(
            """WITH pack AS (
                 INSERT INTO sold_packs (checkout_session, member_id, firings)
                 VALUES (%s, %s, %s)
                 ON CONFLICT (checkout_session) DO NOTHING
                 RETURNING member_id, firings)
               UPDATE members m SET firings_left = m.firings_left + pack.firings
                 FROM pack WHERE m.id = pack.member_id""",
            (checkout.id, UUID(checkout.metadata["member_id"]), firings),
        )
    try:
        resend.Emails.send(
            {
                "from": MAIL_FROM,
                "to": checkout.customer_details.email,
                "subject": f"{firings} firings for your pots",
                "text": (
                    f"Thank you! We have added {firings} firings to your account.\n"
                    "Put your pots on the shelf beside the kiln.\n\nKiln Corner"
                ),
            },
            {"idempotency_key": f"firings-{checkout.id}"},
        )
    except ResendError as error:
        if int(error.code) not in (400, 422):
            raise
        logger.error("no mail about %s: %s", checkout.id, error.error_type)


@app.post("/hooks/stripe")
def stripe_events():
    try:
        event = payments.construct_event(
            request.get_data(), request.headers.get("Stripe-Signature", ""), STRIPE_WEBHOOK_SECRET
        )
    except (ValueError, stripe.SignatureVerificationError):
        return jsonify(problem="signature"), 400
    if event.type in ("checkout.session.completed", "checkout.session.async_payment_succeeded"):
        checkout = event.data.object
        if checkout.payment_status == "paid":
            add_firings(checkout)
    return jsonify(received=True)


@app.errorhandler(HTTPException)
@app.errorhandler(InternalServerError)
def refused(error: HTTPException):
    return jsonify(problem=error.name.lower().replace(" ", "-")), error.code or 500


@app.errorhandler(ValidationError)
def wrong_form(error: ValidationError):
    fields = [".".join(str(part) for part in e["loc"]) for e in error.errors()]
    return jsonify(problem="form", fields=fields), 400


@app.errorhandler(stripe.StripeError)
@app.errorhandler(ResendError)
def service_failed(error: Exception):
    """Stripe sends an event again later when it gets this answer."""
    logger.error("%s failed: %s", request.path, type(error).__name__)
    return jsonify(problem="try-later"), 503
