"""The rowing club: members write down their outings, and the board looks at the figures of a season."""

import logging
from datetime import UTC, date, datetime
from typing import Annotated, Literal
from uuid import UUID

from fastapi import Depends, FastAPI, HTTPException, Path, Query
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings
from supabase import AuthError, create_client

log = logging.getLogger("rowing_club")

FIRST_SEASON = 1998


class Settings(BaseSettings):
    supabase_url: str
    supabase_secret_key: SecretStr


settings = Settings()  # pyright: ignore[reportCallIssue]
supabase = create_client(settings.supabase_url, settings.supabase_secret_key.get_secret_value())

app = FastAPI(title="Harbor Lane Rowing Club", docs_url=None, redoc_url=None, openapi_url=None)
bearer = HTTPBearer(auto_error=False)


def signed_in(
    credentials: Annotated[HTTPAuthorizationCredentials | None, Depends(bearer)],
) -> str:
    """The id of the member behind the access token, once Supabase has checked it."""
    if credentials is None:
        raise HTTPException(401, "signed-out")
    try:
        answer = supabase.auth.get_user(credentials.credentials)
    except AuthError as error:
        raise HTTPException(401, "signed-out") from error
    if answer is None:
        raise HTTPException(401, "signed-out")
    return answer.user.id


Member = Annotated[str, Depends(signed_in)]


def board_only(member: Member) -> str:
    """The people of the board have a row in `board_members`."""
    found = (
        supabase.table("board_members").select("member_id").eq("member_id", member).limit(1).execute()
    )
    if not found.data:
        raise HTTPException(403, "board-only")
    return member


Board = Annotated[str, Depends(board_only)]


class OutingIn(BaseModel):
    boat: str = Field(min_length=2, max_length=60)
    rowed_on: date
    meters: int = Field(gt=0, le=100_000)


class Outing(OutingIn):
    id: UUID


class BoatOfTheSeason(BaseModel):
    boat: str
    outings: int
    meters: int
    strokes: int


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/outings")
def my_outings(
    member: Member,
    order: Annotated[Literal["newest", "longest"], Query()] = "newest",
) -> list[Outing]:
    found = (
        supabase.table("outings")
        .select("id, boat, rowed_on, meters")
        .eq("member_id", member)
        .order("rowed_on" if order == "newest" else "meters", desc=True)
        .limit(50)
        .execute()
    )
    return [Outing.model_validate(row) for row in found.data]


@app.post("/outings", status_code=201)
def write_down(outing: OutingIn, member: Member) -> Outing:
    if outing.rowed_on > datetime.now(UTC).date():
        raise HTTPException(422, "in-the-future")
    row = {"member_id": member, **outing.model_dump(mode="json")}
    added = supabase.table("outings").insert(row).execute()
    return Outing.model_validate(added.data[0])


@app.get("/seasons/{season}")
async def season_in_figures(
    season: Annotated[int, Path(ge=FIRST_SEASON, le=2100)], board: Board
) -> list[BoatOfTheSeason]:
    """The boats of one season with their outings, meters and strokes, for the yearly meeting."""
    log.info("season %d opened by %s", season, board)
    found = supabase.rpc("season_in_figures", {"season": season}).execute()
    return [BoatOfTheSeason.model_validate(row) for row in found.data]
