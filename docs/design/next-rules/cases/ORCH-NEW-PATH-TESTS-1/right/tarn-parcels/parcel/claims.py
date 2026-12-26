"""Tarn Pottery: a customer whose parcel went wrong gets a voucher without waiting for an answer."""

import hashlib
import logging
import secrets
import sqlite3
from collections.abc import Iterator
from datetime import date, timedelta
from typing import Annotated, Literal

from fastapi import Depends, FastAPI, Header, HTTPException
from fastapi.responses import JSONResponse
from openai import OpenAI, OpenAIError
from pydantic import BaseModel, Field, SecretStr, ValidationError
from pydantic_settings import BaseSettings

log = logging.getLogger("tarn")


class Settings(BaseSettings):
    database_file: str
    openai_api_key: SecretStr
    claims_model: str
    notes_model: str


settings = Settings()  # type: ignore[call-arg]
openai = OpenAI(api_key=settings.openai_api_key.get_secret_value(), timeout=20, max_retries=1)
app = FastAPI(title="Tarn Pottery parcels")

VOUCHER_CENTS = 800
DAYS_TO_CLAIM = 30
TRIES_AN_ORDER = 3


def database() -> Iterator[sqlite3.Connection]:
    db = sqlite3.connect(settings.database_file, timeout=5, check_same_thread=False)
    db.row_factory = sqlite3.Row
    db.execute("PRAGMA foreign_keys = ON")
    try:
        yield db
    finally:
        db.close()


Database = Annotated[sqlite3.Connection, Depends(database)]


def signed_in(db: Database, authorization: Annotated[str, Header()] = "") -> int:
    token = authorization.removeprefix("Bearer ")
    row = db.execute(
        "SELECT customer_id FROM sessions WHERE token_hash = ? AND expires_at > datetime('now')",
        [hashlib.sha256(token.encode()).hexdigest()],
    ).fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return row["customer_id"]


CustomerId = Annotated[int, Depends(signed_in)]
Reason = Literal["damaged", "missing", "late", "none"]


class Decision(BaseModel):
    reason: Reason


WHAT_WENT_WRONG = """
You read what a customer of a pottery shop writes about a parcel. Choose one reason.
damaged: something in the parcel arrived broken, chipped or cracked.
missing: the parcel arrived and something that was ordered isn't in it.
late: everything is fine and the parcel only took too long.
none: everything else, such as a color the customer doesn't like, a wrong size or a question.
"""


def what_went_wrong(text: str) -> Reason:
    answer = openai.responses.parse(
        model=settings.claims_model,
        instructions=WHAT_WENT_WRONG,
        input=text,
        text_format=Decision,
        max_output_tokens=200,
        store=False,
    )
    return answer.output_parsed.reason if answer.output_parsed else "none"


class Claim(BaseModel):
    text: str = Field(min_length=10, max_length=2_000)


@app.post("/orders/{order_id}/claim", status_code=201)
def claim(order_id: int, form: Claim, customer_id: CustomerId, db: Database) -> dict[str, str | None]:
    """The voucher is a fixed amount, and each order gets at most one."""
    with db:
        order = db.execute(
            """UPDATE orders SET claim_tries = claim_tries + 1
                WHERE id = ? AND customer_id = ? AND claim_tries < ? AND delivered_on >= ?
            RETURNING promised_on, delivered_on""",
            [
                order_id,
                customer_id,
                TRIES_AN_ORDER,
                (date.today() - timedelta(days=DAYS_TO_CLAIM)).isoformat(),
            ],
        ).fetchone()
    if order is None:
        raise HTTPException(status_code=404, detail="There is no parcel to report here.")
    reason = what_went_wrong(form.text)
    earned = reason in ("damaged", "missing") or (
        reason == "late" and order["delivered_on"] > order["promised_on"]
    )
    code = secrets.token_urlsafe(9) if earned else None
    with db:
        stored = db.execute(
            """INSERT INTO claims (order_id, text, reason) VALUES (?, ?, ?)
               ON CONFLICT (order_id) DO NOTHING RETURNING id""",
            [order_id, form.text, reason],
        ).fetchone()
        if stored is None:
            raise HTTPException(status_code=409, detail="This parcel has been reported.")
        if code:
            db.execute(
                "INSERT INTO vouchers (code, claim_id, customer_id, cents) VALUES (?, ?, ?, ?)",
                [code, stored["id"], customer_id, VOUCHER_CENTS],
            )
    return {"voucher": code}


@app.get("/vouchers")
def own_vouchers(customer_id: CustomerId, db: Database) -> list[dict[str, str | int]]:
    rows = db.execute(
        """SELECT code, cents FROM vouchers WHERE customer_id = ? AND used_at IS NULL
            ORDER BY claim_id DESC LIMIT 50""",
        [customer_id],
    )
    return [dict(row) for row in rows]


WEEK_NOTE = "Tell the packing team in three sentences what went wrong with the parcels of this week."


def write_week_note(db: sqlite3.Connection) -> None:
    """Runs each Monday from `python -m parcel.week`; the packing team reads the note on the board."""
    rows = db.execute(
        """SELECT reason, text FROM claims WHERE created_at >= datetime('now', '-7 days')
            ORDER BY id DESC LIMIT 200"""
    ).fetchall()
    if not rows:
        return
    answer = openai.responses.create(
        model=settings.notes_model,
        instructions=WEEK_NOTE,
        input="\n\n".join(f"{row['reason']}: {row['text']}" for row in rows),
        max_output_tokens=500,
        store=False,
    )
    if answer.status != "completed":
        raise RuntimeError(f"the note ended early: {answer.status}")
    with db:
        db.execute("INSERT INTO week_notes (text) VALUES (?)", [answer.output_text])


@app.exception_handler(OpenAIError)
@app.exception_handler(ValidationError)
def model_did_not_answer(_request: object, error: Exception) -> JSONResponse:
    log.warning("the claim could not be read: %s", type(error).__name__)
    return JSONResponse(status_code=502, content={"detail": "That did not work. Please try again."})
