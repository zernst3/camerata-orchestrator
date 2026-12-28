"""The seed swap: gardeners offer seeds, others ask for a bag, and the office prints the labels."""

import logging
from datetime import date
from typing import Annotated, Any
from uuid import UUID

import httpx
from fastapi import Depends, FastAPI, HTTPException, Query
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings
from supabase import AuthError, create_client

log = logging.getLogger("seed_swap")


class Settings(BaseSettings):
    supabase_url: str
    supabase_secret_key: SecretStr
    parcel_url: str
    parcel_key: SecretStr


settings = Settings()  # pyright: ignore[reportCallIssue]
supabase = create_client(settings.supabase_url, settings.supabase_secret_key.get_secret_value())
parcels = httpx.Client(
    base_url=settings.parcel_url,
    headers={"Authorization": f"Bearer {settings.parcel_key.get_secret_value()}"},
    timeout=10,
)

app = FastAPI(title="Hazelwood Seed Swap", docs_url=None, redoc_url=None, openapi_url=None)

PAGE = 100
LABELS_AT_ONCE = 25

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


Gardener = Annotated[str, Depends(signed_in)]


def office_only(user: Gardener) -> str:
    """The people of the office have a row in `office_staff`."""
    found = supabase.table("office_staff").select("user_id").eq("user_id", user).limit(1).execute()
    if not found.data:
        raise HTTPException(403, "office-only")
    return user


Office = Annotated[str, Depends(office_only)]


class Offer(BaseModel):
    id: UUID
    plant: str
    harvested_on: date
    giver: str
    village: str


class Wish(BaseModel):
    offer_id: UUID
    note: str = Field(default="", max_length=300)


class Label(BaseModel):
    wish_id: UUID
    tracking: str


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


def offer_with_giver(row: Any, giver: Any) -> Offer:
    return Offer(
        id=row["id"],
        plant=row["plant"],
        harvested_on=row["harvested_on"],
        giver=giver["first_name"],
        village=giver["village"],
    )


@app.get("/offers")
def offers(_gardener: Gardener, page: Annotated[int, Query(ge=0, le=500)] = 0) -> list[Offer]:
    """All offers that still have seeds, the newest harvest first."""
    start = page * PAGE
    found = (
        supabase.table("offers")
        .select("id, plant, harvested_on, gardener_id")
        .gt("bags_left", 0)
        .order("harvested_on", desc=True)
        .order("id")
        .range(start, start + PAGE - 1)
        .execute()
    )
    rows: list[Any] = found.data
    gardeners = supabase.table("gardeners").select("id, first_name, village")
    givers = gardeners.in_("id", list({row["gardener_id"] for row in rows})).execute()
    by_id: dict[str, Any] = {giver["id"]: giver for giver in givers.data}
    return [offer_with_giver(row, by_id[row["gardener_id"]]) for row in rows]


@app.post("/wishes", status_code=201)
def ask_for_a_bag(wish: Wish, gardener: Gardener) -> dict[str, UUID]:
    row = {"gardener_id": gardener, "offer_id": str(wish.offer_id), "note": wish.note}
    added: Any = supabase.table("wishes").insert(row).execute().data[0]
    return {"id": added["id"]}


@app.post("/office/labels")
def print_labels(staff: Office) -> list[Label]:
    """Orders a label for each bag that waits. The parcel service takes one parcel a call."""
    waiting = (
        supabase.table("wishes_to_send")
        .select("wish_id, name, street, postcode, town")
        .order("asked_at")
        .limit(LABELS_AT_ONCE)
        .execute()
    )
    labels = []
    for row in waiting.data:
        parcel: Any = row
        answer = parcels.post(
            "/labels",
            json={"to": parcel, "grams": 50},
            headers={"Idempotency-Key": parcel["wish_id"]},
        )
        answer.raise_for_status()
        labels.append(Label(wish_id=parcel["wish_id"], tracking=answer.json()["tracking"]))
    if labels:
        sent = [{"wish_id": str(label.wish_id), "tracking": label.tracking} for label in labels]
        supabase.table("labels").upsert(sent, on_conflict="wish_id").execute()
    log.info("%d labels ordered by %s", len(labels), staff)
    return labels
