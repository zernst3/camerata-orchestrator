"""The workshop of Cobble & Last: customers send photos of worn shoes, cobblers name a price.

The photos go from the customer's phone straight to Cloud Storage. This server keeps the repairs
in Firestore, shows the cobblers the photos and puts finished shoes on the front page.
"""

import logging
import uuid
from datetime import UTC, datetime, timedelta
from typing import Annotated, Any

import firebase_admin
from fastapi import Depends, FastAPI, Header, HTTPException
from firebase_admin import auth, firestore, storage
from firebase_admin.exceptions import FirebaseError
from google.api_core.exceptions import NotFound
from google.cloud.firestore import DocumentSnapshot, Query
from google.cloud.firestore_v1.base_query import FieldFilter
from pydantic import BaseModel, Field
from pydantic_settings import BaseSettings

log = logging.getLogger("workshop")


class Settings(BaseSettings):
    storage_bucket: str
    link_minutes: int = Field(default=15, ge=1, le=60)


settings = Settings()  # type: ignore[call-arg]
firebase_admin.initialize_app(options={"storageBucket": settings.storage_bucket})
db = firestore.client()
bucket = storage.bucket()
repairs = db.collection("repairs")

app = FastAPI(title="Cobble & Last")


class Caller(BaseModel):
    uid: str
    is_cobbler: bool


def signed_in(authorization: Annotated[str, Header()] = "") -> Caller:
    try:
        claims = auth.verify_id_token(authorization.removeprefix("Bearer "), check_revoked=True)
    except (ValueError, FirebaseError) as error:
        raise HTTPException(status_code=401, detail="Please sign in.") from error
    return Caller(uid=claims["uid"], is_cobbler=claims.get("cobbler") is True)


def cobbler(caller: Annotated[Caller, Depends(signed_in)]) -> Caller:
    if not caller.is_cobbler:
        raise HTTPException(status_code=403, detail="Only for the workshop.")
    return caller


SignedIn = Annotated[Caller, Depends(signed_in)]
Cobbler = Annotated[Caller, Depends(cobbler)]


class NewRepair(BaseModel):
    shoe: str = Field(min_length=3, max_length=120)
    wish: str = Field(min_length=3, max_length=1000)
    photos: list[Annotated[str, Field(pattern=r"^[a-z0-9-]{8,64}\.(jpg|png|webp)$")]] = Field(
        min_length=1, max_length=6
    )


def photo_path(customer_id: str, photo: str) -> str:
    return f"repair-photos/{customer_id}/{photo}"


@app.post("/repairs", status_code=201)
def ask_for_repair(form: NewRepair, caller: SignedIn) -> dict[str, str]:
    for photo in form.photos:
        if not bucket.blob(photo_path(caller.uid, photo)).exists():
            raise HTTPException(status_code=422, detail="A photo is still on its way.")
    _, repair = repairs.add(
        {
            "customer_id": caller.uid,
            "shoe": form.shoe,
            "wish": form.wish,
            "photos": form.photos,
            "state": "asked",
            "asked_at": firestore.SERVER_TIMESTAMP,
        }
    )
    return {"id": repair.id}


@app.get("/repairs")
def my_repairs(caller: SignedIn) -> list[dict[str, Any]]:
    found = (
        repairs.where(filter=FieldFilter("customer_id", "==", caller.uid))
        .order_by("asked_at", direction=Query.DESCENDING)
        .limit(50)
        .stream()
    )
    return [summary(entry) for entry in found]


def summary(entry: DocumentSnapshot) -> dict[str, Any]:
    repair = entry.to_dict() or {}
    return {
        "id": entry.id,
        "shoe": repair["shoe"],
        "state": repair["state"],
        "price_cents": repair.get("price_cents"),
    }


def load_repair(repair_id: str) -> dict[str, Any]:
    if "/" in repair_id:
        raise HTTPException(status_code=404, detail="There is no such repair.")
    repair = repairs.document(repair_id).get().to_dict()
    if repair is None:
        raise HTTPException(status_code=404, detail="There is no such repair.")
    return repair


@app.get("/workshop/repairs")
def open_repairs(_: Cobbler) -> list[dict[str, Any]]:
    found = (
        repairs.where(filter=FieldFilter("state", "in", ["asked", "accepted"]))
        .order_by("asked_at")
        .limit(100)
        .stream()
    )
    return [summary(entry) for entry in found]


@app.get("/workshop/repairs/{repair_id}/photos")
def repair_photos(repair_id: str, _: Cobbler) -> list[str]:
    """Links that work for a few minutes, for the screen at the bench."""
    repair = load_repair(repair_id)
    return [
        bucket.blob(photo_path(repair["customer_id"], photo)).generate_signed_url(
            version="v4", expiration=timedelta(minutes=settings.link_minutes), method="GET"
        )
        for photo in repair["photos"]
    ]


class Price(BaseModel):
    price_cents: int = Field(gt=0, le=60_000)
    ready_in_days: int = Field(ge=1, le=60)


@app.put("/workshop/repairs/{repair_id}/price", status_code=204)
def name_price(repair_id: str, price: Price, _: Cobbler) -> None:
    if load_repair(repair_id)["state"] != "asked":
        raise HTTPException(status_code=409, detail="This repair has a price.")
    ready_on = datetime.now(UTC).date() + timedelta(days=price.ready_in_days)
    repairs.document(repair_id).update(
        {"price_cents": price.price_cents, "ready_on": ready_on.isoformat(), "state": "priced"}
    )


class Finished(BaseModel):
    photo: str = Field(pattern=r"^[a-z0-9-]{8,64}\.(jpg|png|webp)$")
    customer_agrees: bool


@app.post("/workshop/repairs/{repair_id}/showcase", status_code=201)
def show_on_front_page(repair_id: str, form: Finished, _: Cobbler) -> dict[str, str]:
    """Copies one photo of a finished pair to the front page, when its owner said yes."""
    repair = load_repair(repair_id)
    if not form.customer_agrees or form.photo not in repair["photos"]:
        raise HTTPException(status_code=422, detail="This photo stays in the workshop.")
    source = bucket.blob(photo_path(repair["customer_id"], form.photo))
    picture = f"showcase/{uuid.uuid4()}.{form.photo.rsplit('.', 1)[1]}"
    try:
        bucket.copy_blob(source, bucket, picture)
    except NotFound as error:
        log.warning("photo of repair %s is gone", repair_id)
        raise HTTPException(status_code=404, detail="The photo is gone.") from error
    return {"picture": picture}
