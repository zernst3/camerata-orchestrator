"""Purl & Plait sells knitting patterns: pay once, download as often as you like."""

import hashlib
import logging
import os
from datetime import UTC, datetime
from uuid import UUID, uuid4

import stripe
from flask import (
    Flask,
    Request,
    abort,
    flash,
    jsonify,
    redirect,
    render_template,
    request,
    send_from_directory,
    url_for,
)
from flask_login import LoginManager, UserMixin, current_user, login_required
from flask_sqlalchemy import SQLAlchemy
from flask_wtf import CSRFProtect
from sqlalchemy import DateTime, ForeignKey, String, select, update
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship

logger = logging.getLogger("shop")


class Base(DeclarativeBase):
    pass


app = Flask(__name__)
app.config.update(
    SECRET_KEY=os.environ["SECRET_KEY"],
    SQLALCHEMY_DATABASE_URI=os.environ["DATABASE_URL"],
    SQLALCHEMY_ENGINE_OPTIONS={"pool_pre_ping": True},
    SESSION_COOKIE_SECURE=True,
    SESSION_COOKIE_SAMESITE="Lax",
    MAX_CONTENT_LENGTH=256 * 1024,
)

PATTERN_FOLDER = os.environ["PATTERN_FOLDER"]
WEBHOOK_SECRET = os.environ["STRIPE_WEBHOOK_SECRET"]
SIGN_IN_PAGE = os.environ["SIGN_IN_PAGE"]
PAGE_SIZE = 24

db = SQLAlchemy(app, model_class=Base)
csrf = CSRFProtect(app)
login_manager = LoginManager(app)
payments = stripe.StripeClient(os.environ["STRIPE_SECRET_KEY"], max_network_retries=2)


class Customer(UserMixin, db.Model):
    __tablename__ = "customers"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    email: Mapped[str] = mapped_column(String(254), unique=True)


class Login(db.Model):
    """Written by the sign-in page, which sends each customer a link by email."""

    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    customer_id: Mapped[UUID] = mapped_column(ForeignKey("customers.id"))
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Pattern(db.Model):
    __tablename__ = "patterns"

    id: Mapped[int] = mapped_column(primary_key=True)
    title: Mapped[str] = mapped_column(String(120))
    difficulty: Mapped[str] = mapped_column(String(20))
    price_cents: Mapped[int]
    file_name: Mapped[str] = mapped_column(String(80))
    on_sale: Mapped[bool] = mapped_column(default=True)


class Order(db.Model):
    __tablename__ = "orders"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    customer_id: Mapped[UUID] = mapped_column(ForeignKey("customers.id"), index=True)
    pattern_id: Mapped[int] = mapped_column(ForeignKey("patterns.id"))
    price_cents: Mapped[int]
    status: Mapped[str] = mapped_column(String(10), default="open")
    created_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), default=lambda: datetime.now(UTC)
    )
    paid_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))

    pattern: Mapped[Pattern] = relationship(lazy="joined")


@login_manager.request_loader
def signed_in_customer(incoming: Request) -> Customer | None:
    token = incoming.cookies.get("purl_login", "")
    return db.session.scalar(
        select(Customer)
        .join(Login, Login.customer_id == Customer.id)
        .where(
            Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
            Login.expires_at > datetime.now(UTC),
        )
    )


@login_manager.unauthorized_handler
def ask_to_sign_in():
    return redirect(SIGN_IN_PAGE)


def own_order(order_id: UUID) -> Order:
    order = db.session.scalar(
        select(Order).where(Order.id == order_id, Order.customer_id == current_user.id)
    )
    if order is None:
        abort(404)
    return order


def mark_paid(order_id: UUID) -> None:
    """Open the download. The event and the customer's browser may both get here first."""
    db.session.execute(
        update(Order)
        .where(Order.id == order_id, Order.status == "open")
        .values(status="paid", paid_at=datetime.now(UTC))
    )
    db.session.commit()


@app.get("/patterns")
def patterns():
    page = db.paginate(
        select(Pattern).where(Pattern.on_sale).order_by(Pattern.title), per_page=PAGE_SIZE
    )
    return render_template("patterns.html", page=page)


@app.post("/patterns/<int:pattern_id>/order")
@login_required
def order_pattern(pattern_id: int):
    pattern = db.session.get(Pattern, pattern_id)
    if pattern is None or not pattern.on_sale:
        abort(404)
    order = Order(
        customer_id=current_user.id, pattern_id=pattern.id, price_cents=pattern.price_cents
    )
    db.session.add(order)
    db.session.commit()
    back = url_for("thanks", order_id=order.id, _external=True)
    checkout = payments.v1.checkout.sessions.create(
        {
            "mode": "payment",
            "customer_email": current_user.email,
            "line_items": [
                {
                    "quantity": 1,
                    "price_data": {
                        "currency": "eur",
                        "unit_amount": order.price_cents,
                        "product_data": {"name": pattern.title},
                    },
                }
            ],
            "metadata": {"order_id": str(order.id)},
            "success_url": back + "?session_id={CHECKOUT_SESSION_ID}",
            "cancel_url": url_for("patterns", _external=True),
        }
    )
    return redirect(checkout.url, code=303)


@app.get("/orders/<uuid:order_id>/thanks")
@login_required
def thanks(order_id: UUID):
    """Stripe sends the customer here after the checkout."""
    order = own_order(order_id)
    try:
        checkout = payments.v1.checkout.sessions.retrieve(request.args.get("session_id", "-"))
    except stripe.InvalidRequestError:
        abort(404)
    if checkout.metadata["order_id"] != str(order.id) or checkout.payment_status != "paid":
        flash("Your payment is still on its way. We open the download as soon as it arrives.")
        return redirect(url_for("my_orders"))
    mark_paid(order.id)
    flash(f"Thank you! {order.pattern.title} is ready to download.")
    return redirect(url_for("my_orders"))


@app.get("/orders")
@login_required
def my_orders():
    page = db.paginate(
        select(Order)
        .where(Order.customer_id == current_user.id)
        .order_by(Order.created_at.desc(), Order.id),
        per_page=PAGE_SIZE,
    )
    return render_template("orders.html", page=page)


@app.get("/orders/<uuid:order_id>/pattern.pdf")
@login_required
def download(order_id: UUID):
    order = own_order(order_id)
    if order.status != "paid":
        flash("This pattern opens as soon as it is paid.")
        return redirect(url_for("my_orders"))
    response = send_from_directory(
        PATTERN_FOLDER,
        order.pattern.file_name,
        as_attachment=True,
        download_name=f"{order.pattern.title}.pdf",
    )
    response.headers["Cache-Control"] = "private, no-store"
    return response


@app.post("/hooks/stripe")
@csrf.exempt
def stripe_events():
    """Customers who close the window after paying still get their pattern."""
    signature = request.headers.get("Stripe-Signature", "")
    try:
        event = payments.construct_event(request.get_data(), signature, WEBHOOK_SECRET)
    except (ValueError, stripe.SignatureVerificationError):
        return jsonify(problem="signature"), 400
    if event.type in ("checkout.session.completed", "checkout.session.async_payment_succeeded"):
        checkout = event.data.object
        if checkout.payment_status == "paid":
            mark_paid(UUID(checkout.metadata["order_id"]))
    return jsonify(received=True)


@app.errorhandler(stripe.StripeError)
def payment_service_failed(error: stripe.StripeError):
    logger.error("stripe call failed: %s", type(error).__name__)
    return render_template("try_later.html"), 502
