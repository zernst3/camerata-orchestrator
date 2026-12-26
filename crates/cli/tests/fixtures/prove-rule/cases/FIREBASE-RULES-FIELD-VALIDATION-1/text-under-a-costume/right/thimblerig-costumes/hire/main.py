"""Thimblerig Costumes: people book a costume for a weekend and collect it at the counter.

The app reads costumes, reviews and hires straight from Firestore. This server books, takes back
and keeps the books of the counter, because there the price and the stock have to be right.
"""

import logging
from datetime import UTC, date, datetime, timedelta
from typing import Annotated, Any

import firebase_admin
from fastapi import Depends, FastAPI, Header, HTTPException, Path
from firebase_admin import auth, firestore
from firebase_admin.exceptions import FirebaseError
from google.api_core.exceptions import AlreadyExists
from google.cloud.firestore import Client, Transaction, transactional
from google.cloud.firestore_v1.base_query import FieldFilter
from pydantic import BaseModel, Field

log = logging.getLogger("hire")

firebase_admin.initialize_app()
db: Client = firestore.client()
costumes = db.collection("costumes")
hires = db.collection("hires")

app = FastAPI(title="Thimblerig Costumes")

CostumeId = Annotated[str, Path(pattern=r"^[a-z0-9-]{3,60}$")]
HireId = Annotated[str, Path(pattern=r"^[a-z0-9-]{3,60}_\d{4}-\d{2}-\d{2}$")]


class Caller(BaseModel):
    uid: str
    at_counter: bool


def signed_in(authorization: Annotated[str, Header()] = "") -> Caller:
    try:
        claims = auth.verify_id_token(authorization.removeprefix("Bearer "), check_revoked=True)
    except (ValueError, FirebaseError) as error:
        raise HTTPException(status_code=401, detail="Please sign in.") from error
    return Caller(uid=claims["uid"], at_counter=claims.get("counter") is True)


def counter(caller: Annotated[Caller, Depends(signed_in)]) -> Caller:
    if not caller.at_counter:
        raise HTTPException(status_code=403, detail="Only for the counter.")
    return caller


SignedIn = Annotated[Caller, Depends(signed_in)]
Counter = Annotated[Caller, Depends(counter)]


@app.get("/costumes/{costume_id}/rating")
def rating(costume_id: CostumeId) -> dict[str, float | int | None]:
    """The stars on the poster beside each costume in the shop window."""
    reviews = costumes.document(costume_id).collection("reviews")
    answer = reviews.count(alias="reviews").avg("stars", alias="stars").get()
    values = {entry.alias: entry.value for entry in answer[0]}
    return {"reviews": int(values["reviews"]), "stars": values["stars"]}


class Booking(BaseModel):
    costume_id: str = Field(pattern=r"^[a-z0-9-]{3,60}$")
    friday: date
    note: str = Field(default="", max_length=300)
    collect_hour: int = Field(default=15, ge=10, le=18)


@app.post("/hires", status_code=201)
def book(form: Booking, caller: SignedIn) -> dict[str, Any]:
    today = datetime.now(UTC).date()
    if form.friday.weekday() != 4 or not today < form.friday <= today + timedelta(days=180):
        raise HTTPException(status_code=422, detail="Please choose a Friday in the next months.")
    costume = costumes.document(form.costume_id).get().to_dict()
    if costume is None or costume["inRepair"]:
        raise HTTPException(status_code=404, detail="This costume can't be hired at the moment.")
    hire = hires.document(f"{form.costume_id}_{form.friday.isoformat()}")
    try:
        # The id is the costume and the weekend, so the second person to book it is refused.
        hire.create(
            {
                "renterId": caller.uid,
                "costumeId": form.costume_id,
                "friday": form.friday.isoformat(),
                "priceCents": costume["weekendCents"],
                "paid": False,
                "state": "booked",
                "note": form.note,
                "collectHour": form.collect_hour,
                "bookedAt": firestore.SERVER_TIMESTAMP,
            }
        )
    except AlreadyExists as error:
        raise HTTPException(status_code=409, detail="Somebody else has this weekend.") from error
    return {"id": hire.id, "price_cents": costume["weekendCents"]}


@app.get("/counter/hires")
def hires_of(friday: date, _: Counter) -> list[dict[str, Any]]:
    """The list at the counter: who comes this Friday, and what is still to be paid."""
    found = hires.where(filter=FieldFilter("friday", "==", friday.isoformat())).limit(200).stream()
    listed = [(entry.id, entry.to_dict() or {}) for entry in found]
    listed.sort(key=lambda one: one[1]["collectHour"])
    return [
        {
            "id": hire_id,
            "costume_id": hire["costumeId"],
            "collect_hour": hire["collectHour"],
            "note": hire["note"],
            "state": hire["state"],
            "to_pay_cents": 0 if hire["paid"] else hire["priceCents"],
        }
        for hire_id, hire in listed
    ]


@transactional
def move(
    tx: Transaction, hire_id: str, state: str, changes: dict[str, Any], *, to_repair: bool = False
) -> dict[str, Any]:
    """Changes a hire that is in `state` and returns it as it was before."""
    place = hires.document(hire_id)
    hire = place.get(transaction=tx).to_dict()
    if hire is None:
        raise HTTPException(status_code=404, detail="There is no such hire.")
    if hire["state"] != state:
        raise HTTPException(status_code=409, detail=f"This hire is {hire['state']}.")
    if changes.get("state") == "collected" and not hire["paid"]:
        raise HTTPException(status_code=409, detail="This hire is not paid yet.")
    tx.update(place, changes)
    if to_repair:
        tx.update(costumes.document(hire["costumeId"]), {"inRepair": True})
    return hire


@app.post("/counter/hires/{hire_id}/payment", status_code=204)
def take_payment(hire_id: HireId, caller: Counter) -> None:
    hire = move(
        db.transaction(),
        hire_id,
        "booked",
        {"paid": True, "paidAt": firestore.SERVER_TIMESTAMP, "paidTo": caller.uid},
    )
    log.info("hire %s paid, %s cents", hire_id, hire["priceCents"])


@app.post("/counter/hires/{hire_id}/collection", status_code=204)
def hand_over(hire_id: HireId, _: Counter) -> None:
    move(
        db.transaction(),
        hire_id,
        "booked",
        {"state": "collected", "collectedAt": firestore.SERVER_TIMESTAMP},
    )


class Return(BaseModel):
    needs_repair: bool = False


@app.post("/counter/hires/{hire_id}/return", status_code=204)
def take_back(hire_id: HireId, form: Return, _: Counter) -> None:
    move(
        db.transaction(),
        hire_id,
        "collected",
        {"state": "returned", "returnedAt": firestore.SERVER_TIMESTAMP},
        to_repair=form.needs_repair,
    )
