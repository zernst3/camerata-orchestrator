"""Second Turn Cameras sells used cameras for their owners and pays the owners their share.

The website takes the orders and the payments. This is the part that the office works with.
"""

import hashlib
import logging
import time
from collections.abc import Callable
from contextlib import asynccontextmanager
from datetime import date
from typing import Annotated, Any, Literal
from uuid import UUID

import resend
import stripe
from fastapi import BackgroundTasks, Depends, FastAPI, Header, HTTPException, Request
from fastapi.responses import JSONResponse
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field
from pydantic_settings import BaseSettings
from resend.exceptions import ResendError

logger = logging.getLogger("office")


class Settings(BaseSettings):
    database_url: str
    stripe_secret_key: str
    resend_api_key: str
    mail_from: str


settings = Settings()  # type: ignore[call-arg]
resend.api_key = settings.resend_api_key
payments = stripe.StripeClient(
    settings.stripe_secret_key,
    http_client=stripe.RequestsClient(timeout=15),
    max_network_retries=0,
)
pool = ConnectionPool(
    settings.database_url, min_size=1, max_size=8, open=False, kwargs={"row_factory": dict_row}
)


@asynccontextmanager
async def lifespan(_app: FastAPI):
    pool.open()
    try:
        yield
    finally:
        pool.close()


app = FastAPI(title="Second Turn Cameras, office", lifespan=lifespan)


def office_staff(authorization: Annotated[str, Header()] = "") -> UUID:
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() != "bearer" or not token:
        raise HTTPException(401, "Sign in first")
    with pool.connection() as conn:
        staff = conn.execute(
            """SELECT s.id FROM staff_sessions n JOIN staff s ON s.id = n.staff_id
                WHERE n.token_hash = %s AND n.expires_at > now() AND s.role = 'office'""",
            (hashlib.sha256(token.encode()).hexdigest(),),
        ).fetchone()
    if staff is None:
        raise HTTPException(401, "Sign in first")
    return staff["id"]


Staff = Annotated[UUID, Depends(office_staff)]


class Payout(BaseModel):
    id: UUID
    owner: str
    month: date
    cents: int
    status: Literal["ready", "sending", "sent"]


class Listing(BaseModel):
    asking_cents: int = Field(ge=1_000, le=2_000_000)
    condition: Literal["like new", "good", "well used"]
    remarks: str = Field(default="", max_length=600)


def may_work_next_time(error: Exception) -> bool:
    if isinstance(error, ResendError):
        return int(error.code) >= 500
    return isinstance(error, (stripe.APIConnectionError, stripe.APIError))


def call_with_patience[T](call: Callable[[], T]) -> T:
    """Calls another service up to three times when it is down or doesn't answer in time."""
    for pause in (1, 3):
        try:
            return call()
        except (stripe.StripeError, ResendError) as error:
            if not may_work_next_time(error):
                raise
            logger.warning("no answer (%s), next try in %s s", type(error).__name__, pause)
            time.sleep(pause)
    return call()


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.put("/cameras/{camera_id}/listing", status_code=204)
def change_listing(camera_id: UUID, listing: Listing, _staff_id: Staff) -> None:
    with pool.connection() as conn:
        changed = conn.execute(
            """UPDATE cameras SET asking_cents = %s, condition = %s, remarks = %s
                WHERE id = %s AND sold_at IS NULL""",
            (listing.asking_cents, listing.condition, listing.remarks, camera_id),
        )
    if changed.rowcount == 0:
        raise HTTPException(404, "No camera for sale has this number")


@app.post("/orders/{order_id}/refund")
def refund_order(order_id: UUID, staff_id: Staff) -> dict[str, str]:
    """Give back the whole price of a camera that was returned within 14 days.

    The owner's share only becomes ready after these 14 days.
    """
    with pool.connection() as conn:
        order = conn.execute(
            """UPDATE orders SET status = 'refunding', refunded_by = %s
                WHERE id = %s AND status IN ('paid', 'refunding')
                  AND delivered_at > now() - interval '14 days'
               RETURNING payment_intent""",
            (staff_id, order_id),
        ).fetchone()
    if order is None:
        raise HTTPException(409, "This order can't be refunded")
    try:
        payments.v1.refunds.create({"payment_intent": order["payment_intent"]})
    except stripe.InvalidRequestError as error:
        if error.code != "charge_already_refunded":
            raise
    with pool.connection() as conn:
        conn.execute(
            "UPDATE orders SET status = 'refunded' WHERE id = %s AND status = 'refunding'",
            (order_id,),
        )
    return {"status": "refunded"}


@app.get("/payouts")
def payouts(
    _staff_id: Staff, status: Literal["ready", "sending", "sent"] = "ready"
) -> list[Payout]:
    """What the office works through each month.

    A payout that stays in `sending` got no clear answer. The office looks it up in Stripe's
    dashboard by the payout's number and settles it by hand.
    """
    with pool.connection() as conn:
        rows = conn.execute(
            """SELECT p.id, o.name AS owner, p.month, p.cents, p.status
                 FROM payouts p JOIN owners o ON o.id = p.owner_id
                WHERE p.status = %s ORDER BY p.month DESC, o.name LIMIT 200""",
            (status,),
        ).fetchall()
    return [Payout(**row) for row in rows]


def tell_owner(payout_id: UUID, payout: dict[str, Any]) -> None:
    mail: resend.Emails.SendParams = {
        "from": settings.mail_from,
        "to": payout["email"],
        "subject": f"Your share for {payout['month']:%B %Y}",
        "text": (
            f"Hello {payout['name']},\n\n"
            f"we have sent you {payout['cents'] / 100:.2f} euros for the cameras we sold for you.\n"
            "It usually takes two working days to arrive.\n\nSecond Turn Cameras"
        ),
    }
    try:
        call_with_patience(
            lambda: resend.Emails.send(
                mail,
                {"idempotency_key": f"payout-mail-{payout_id}"},
            )
        )
    except ResendError as error:
        logger.error("no mail about payout %s: %s", payout_id, error.error_type)


@app.post("/payouts/{payout_id}/release")
def release_payout(payout_id: UUID, staff_id: Staff, later: BackgroundTasks) -> dict[str, str]:
    """Send an owner's share for one month to their Stripe account."""
    with pool.connection() as conn:
        payout = conn.execute(
            """UPDATE payouts p
                  SET status = 'sending', tries = p.tries + 1, released_by = %s, released_at = now()
                 FROM owners o
                WHERE p.id = %s AND p.status = 'ready' AND o.id = p.owner_id
               RETURNING p.cents, p.month, p.tries, o.name, o.email, o.stripe_account""",
            (staff_id, payout_id),
        ).fetchone()
    if payout is None:
        raise HTTPException(409, "This payout isn't waiting to be released")
    try:
        transfer = call_with_patience(
            lambda: payments.v1.transfers.create(
                {
                    "amount": payout["cents"],
                    "currency": "eur",
                    "destination": payout["stripe_account"],
                    "metadata": {"payout_id": str(payout_id)},
                },
                {"idempotency_key": f"payout-{payout_id}-{payout['tries']}"},
            )
        )
    except stripe.InvalidRequestError as error:
        logger.warning("payout %s refused by Stripe: %s", payout_id, error.code)
        with pool.connection() as conn:
            conn.execute(
                "UPDATE payouts SET status = 'ready' WHERE id = %s AND status = 'sending'",
                (payout_id,),
            )
        raise HTTPException(409, "Stripe refused this payout. Check the owner's account.") from None
    with pool.connection() as conn:
        conn.execute(
            """UPDATE payouts SET status = 'sent', transfer = %s, sent_at = now()
                WHERE id = %s AND status = 'sending'""",
            (transfer.id, payout_id),
        )
    later.add_task(tell_owner, payout_id, payout)
    return {"status": "sent"}


@app.exception_handler(stripe.StripeError)
def stripe_failed(request: Request, error: stripe.StripeError) -> JSONResponse:
    logger.error("%s %s: %s", request.method, request.url.path, type(error).__name__)
    return JSONResponse({"detail": "Stripe didn't answer. Look at the list again."}, 502)
