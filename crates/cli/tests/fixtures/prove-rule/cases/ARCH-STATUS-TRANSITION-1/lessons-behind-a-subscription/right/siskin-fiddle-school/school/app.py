"""The Siskin fiddle school: video lessons for everybody who has a subscription."""

import atexit
import hashlib
import logging
import os
from functools import wraps
from uuid import UUID

import stripe
from flask import Flask, Response, abort, g, jsonify, request
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from werkzeug.exceptions import HTTPException

WEB_ADDRESS = os.environ["WEB_ADDRESS"]
LESSONS_PRICE = os.environ["STRIPE_LESSONS_PRICE"]
WEBHOOK_SECRET = os.environ["STRIPE_WEBHOOK_SECRET"]
STAGES = ("want-to-learn", "learning", "know-it")

logger = logging.getLogger("school")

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
    kwargs={"row_factory": dict_row, "options": "-c statement_timeout=5000"},
)
atexit.register(pool.close)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 512 * 1024


def signed_in(view):
    """Lets a request pass when it carries a session, and notes whose it is."""

    @wraps(view)
    def checked(*args, **kwargs):
        token = request.headers.get("Authorization", "").removeprefix("Bearer ")
        with pool.connection() as db:
            g.player = db.execute(
                """
                SELECT p.id, p.email, p.teaches, p.subscription_status
                FROM sessions s JOIN players p ON p.id = s.player_id
                WHERE s.token_hash = %s AND s.expires_at > now()
                """,
                [hashlib.sha256(token.encode()).hexdigest()],
            ).fetchone()
        if g.player is None:
            abort(401, "sign in first")
        return view(*args, **kwargs)

    return checked


def json_body() -> dict:
    body = request.get_json()
    if not isinstance(body, dict):
        abort(400, "an object is expected")
    return body


def has_lessons() -> bool:
    """Stripe tries a card again for two weeks. Until it gives up the lessons stay open."""
    return g.player["subscription_status"] in ("active", "past_due")


@app.get("/healthz")
def healthz():
    return jsonify(status="ok")


@app.get("/lessons")
def list_lessons():
    """The titles are there for everybody, also before a subscription."""
    with pool.connection() as db:
        lessons = db.execute(
            """
            SELECT id, title, minutes FROM lessons
            WHERE published_at <= now() ORDER BY published_at DESC, id DESC LIMIT 200
            """
        ).fetchall()
    return jsonify(lessons=lessons)


@app.get("/lessons/<int:lesson_id>/video")
@signed_in
def lesson_video(lesson_id: int):
    """The web server in front sends the film itself."""
    if not has_lessons():
        abort(402, "this needs a subscription")
    with pool.connection() as db:
        lesson = db.execute(
            "SELECT video_key FROM lessons WHERE id = %s AND published_at <= now()", [lesson_id]
        ).fetchone()
    if lesson is None:
        abort(404, "no such lesson")
    return Response(
        mimetype="video/mp4",
        headers={
            "Cache-Control": "private, no-store",
            "X-Accel-Redirect": f"/films/{lesson['video_key']}",
        },
    )


@app.put("/lessons/<int:lesson_id>/practice")
@signed_in
def note_practice(lesson_id: int):
    """Players sort the tunes of their own list as they like."""
    stage = json_body().get("stage")
    if stage not in STAGES:
        abort(400, "stage is not one of ours")
    with pool.connection() as db:
        noted = db.execute(
            """
            INSERT INTO practice (player_id, lesson_id, stage)
            SELECT %s, id, %s FROM lessons WHERE id = %s AND published_at <= now()
            ON CONFLICT (player_id, lesson_id) DO UPDATE SET stage = excluded.stage
            """,
            [g.player["id"], stage, lesson_id],
        )
    if noted.rowcount == 0:
        abort(404, "no such lesson")
    return "", 204


@app.post("/subscription/checkout")
@signed_in
def open_checkout():
    if has_lessons():
        abort(409, "there is a subscription already")
    session = payments.v1.checkout.sessions.create(
        params={
            "mode": "subscription",
            "client_reference_id": str(g.player["id"]),
            "customer_email": g.player["email"],
            "line_items": [{"price": LESSONS_PRICE, "quantity": 1}],
            "success_url": f"{WEB_ADDRESS}/welcome",
            "cancel_url": f"{WEB_ADDRESS}/lessons",
        }
    )
    return jsonify(payAt=session.url)


def start_subscription(session: stripe.checkout.Session) -> None:
    """Notes which subscription belongs to the player who came from the checkout."""
    player_id = UUID(session.client_reference_id)
    subscription = payments.v1.subscriptions.retrieve(str(session.subscription))
    with pool.connection() as db:
        db.execute(
            """
            UPDATE players SET subscription_id = %s, subscription_status = %s
            WHERE id = %s AND (subscription_id = %s OR subscription_status NOT IN ('active', 'past_due'))
            """,
            [subscription.id, subscription.status, player_id, subscription.id],
        )


def save_subscription(subscription: stripe.Subscription) -> None:
    with pool.connection() as db:
        db.execute(
            "UPDATE players SET subscription_status = %s WHERE subscription_id = %s",
            [subscription.status, subscription.id],
        )


@app.post("/hooks/stripe")
def stripe_event():
    try:
        event = payments.construct_event(
            request.get_data(), request.headers.get("Stripe-Signature", ""), WEBHOOK_SECRET
        )
    except (ValueError, stripe.SignatureVerificationError):
        abort(400, "signature does not match")
    match event.type:
        case "checkout.session.completed":
            start_subscription(event.data.object)
        case "customer.subscription.updated" | "customer.subscription.deleted":
            save_subscription(payments.v1.subscriptions.retrieve(event.data.object.id))
    return jsonify(received=True)


@app.get("/recordings/waiting")
@signed_in
def waiting_recordings():
    if not g.player["teaches"]:
        abort(403, "teachers only")
    with pool.connection() as db:
        waiting = db.execute(
            """
            SELECT r.id, r.sent_at, l.title, p.name
            FROM recordings r
            JOIN lessons l ON l.id = r.lesson_id
            JOIN players p ON p.id = r.player_id
            WHERE r.status = 'waiting' ORDER BY r.sent_at, r.id LIMIT 50
            """
        ).fetchall()
    return jsonify(recordings=waiting)


@app.post("/recordings/<uuid:recording_id>/answer")
@signed_in
def answer_recording(recording_id: UUID):
    """A teacher listens to a recording once and writes back what to work on."""
    if not g.player["teaches"]:
        abort(403, "teachers only")
    text = json_body().get("text")
    if not isinstance(text, str) or not 1 <= len(text.strip()) <= 4000:
        abort(400, "text is missing or too long")
    with pool.connection() as db:
        answered = db.execute(
            """
            UPDATE recordings SET status = 'answered', answer = %s, answered_by = %s
            WHERE id = %s AND status = 'waiting'
            """,
            [text.strip(), g.player["id"], recording_id],
        )
    if answered.rowcount == 0:
        abort(409, "this recording has its answer")
    return "", 204


@app.errorhandler(stripe.StripeError)
def payments_not_available(error: stripe.StripeError):
    logger.error("Stripe did not answer: %s", type(error).__name__)
    return jsonify(problem="payments are not available"), 503


@app.errorhandler(HTTPException)
def refused(error: HTTPException):
    return jsonify(problem=error.description), error.code
