"""The repair cafe: visitors book a table, and the donation box reports what people pay by card."""

import asyncio
import hashlib
import hmac
import logging
from datetime import UTC, date, datetime, timedelta
from typing import Annotated, Any, Literal
from uuid import UUID

from fastapi import Depends, FastAPI, Header, HTTPException, Query, Request, Response
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import AwareDatetime, BaseModel, Field, SecretStr, ValidationError
from pydantic_settings import BaseSettings
from supabase import AuthError, create_client

log = logging.getLogger("repair_cafe")


class Settings(BaseSettings):
    supabase_url: str
    supabase_secret_key: SecretStr
    donation_box_secret: SecretStr


settings = Settings()  # pyright: ignore[reportCallIssue]
supabase = create_client(settings.supabase_url, settings.supabase_secret_key.get_secret_value())

app = FastAPI(title="Willowbrook Repair Cafe", docs_url=None, redoc_url=None, openapi_url=None)

BOX_MESSAGE_BYTES = 2048
BOX_MESSAGE_AGE = timedelta(minutes=10)
BOOKING_DAYS = 60

bearer = HTTPBearer(auto_error=False)


def signed_in(
    credentials: Annotated[HTTPAuthorizationCredentials | None, Depends(bearer)],
) -> str:
    """The id of the person behind the access token, once Supabase has checked it."""
    if credentials is None:
        raise HTTPException(401, "signed-out")
    try:
        answer = supabase.auth.get_user(credentials.credentials)
    except AuthError as error:
        raise HTTPException(401, "signed-out") from error
    if answer is None:
        raise HTTPException(401, "signed-out")
    return answer.user.id


Visitor = Annotated[str, Depends(signed_in)]


class RepairDay(BaseModel):
    id: UUID
    held_on: date
    place: str


class BookingIn(BaseModel):
    repair_day_id: UUID
    kind: Literal["electric", "textile", "bicycle", "furniture"]
    broken: str = Field(min_length=5, max_length=500)


class Booking(BookingIn):
    id: UUID


class Donation(BaseModel):
    payment_id: UUID
    cents: int = Field(gt=0, le=100_000)
    paid_at: AwareDatetime


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/repair-days")
def repair_days(until: Annotated[date | None, Query()] = None) -> list[RepairDay]:
    today = datetime.now(UTC).date()
    last = min(until or today + timedelta(days=BOOKING_DAYS), today + timedelta(days=BOOKING_DAYS))
    found = (
        supabase.table("repair_days")
        .select("id, held_on, place")
        .gte("held_on", today.isoformat())
        .lte("held_on", last.isoformat())
        .order("held_on")
        .limit(20)
        .execute()
    )
    return [RepairDay.model_validate(row) for row in found.data]


@app.post("/bookings", status_code=201)
def book_table(booking: BookingIn, visitor: Visitor) -> Booking:
    row = {"visitor_id": visitor, **booking.model_dump(mode="json")}
    added = supabase.table("bookings").insert(row).execute()
    return Booking.model_validate(added.data[0])


@app.delete("/bookings/{booking_id}", status_code=204)
def cancel_booking(booking_id: UUID, visitor: Visitor) -> None:
    removed = (
        supabase.table("bookings")
        .delete()
        .eq("id", str(booking_id))
        .eq("visitor_id", visitor)
        .execute()
    )
    if not removed.data:
        raise HTTPException(404, "booking")


def sent_by_the_box(body: bytes, signature: str) -> bool:
    secret = settings.donation_box_secret.get_secret_value().encode()
    expected = hmac.new(secret, body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected.encode(), signature.encode())


def keep_donation(donation: Donation) -> list[Any]:
    """Adds one donation. The box repeats a message until it gets an answer."""
    added = (
        supabase.table("donations")
        .upsert(donation.model_dump(mode="json"), on_conflict="payment_id", ignore_duplicates=True)
        .execute()
    )
    return added.data


@app.post("/donation-box")
async def donation_paid(
    request: Request,
    content_length: Annotated[int | None, Header()] = None,
    x_box_signature: Annotated[str, Header()] = "",
) -> Response:
    if content_length is None or content_length > BOX_MESSAGE_BYTES:
        raise HTTPException(413, "too-long")
    body = await request.body()
    if not sent_by_the_box(body, x_box_signature):
        raise HTTPException(401, "signature")
    try:
        donation = Donation.model_validate_json(body)
    except ValidationError as error:
        raise HTTPException(400, "message") from error
    if abs(datetime.now(UTC) - donation.paid_at) > BOX_MESSAGE_AGE:
        raise HTTPException(400, "too-old")
    added = await asyncio.to_thread(keep_donation, donation)
    if not added:
        log.info("donation %s was there already", donation.payment_id)
    return Response(status_code=204)
