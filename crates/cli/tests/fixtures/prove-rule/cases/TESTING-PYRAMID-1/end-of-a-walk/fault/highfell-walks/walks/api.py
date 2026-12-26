"""The member area of the Highfell walking club."""

import os
from collections.abc import Iterator
from pathlib import Path
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException, status
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel, Field

from walks.store import Member, Store, open_store

app = FastAPI(title="Highfell walks", docs_url=None, redoc_url=None, openapi_url=None)


def store() -> Iterator[Store]:
    yield from open_store(Path(os.environ["WALKS_DATABASE"]))


StoreOfRequest = Annotated[Store, Depends(store)]
bearer = HTTPBearer(auto_error=False)


def signed_in(
    walks: StoreOfRequest,
    credentials: Annotated[HTTPAuthorizationCredentials | None, Depends(bearer)],
) -> Member:
    member = walks.member_of_session(credentials.credentials) if credentials else None
    if member is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, headers={"WWW-Authenticate": "Bearer"})
    return member


SignedIn = Annotated[Member, Depends(signed_in)]


class Party(BaseModel):
    adults: int = Field(ge=0, le=6)
    children: int = Field(ge=0, le=6)


def guided_party(party: Party) -> Party:
    """The club's rule for the hills: up to three children walk with each adult."""
    if party.adults == 0 or party.children > 3 * party.adults:
        raise HTTPException(
            status.HTTP_422_UNPROCESSABLE_CONTENT, "Every three children need an adult."
        )
    return party


def warden(member: SignedIn) -> Member:
    if not member.is_warden:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "Only wardens call off a walk.")
    return member


@app.get("/walks/mine")
def my_walks(member: SignedIn, walks: StoreOfRequest) -> list[dict[str, object]]:
    return walks.walks_of(member)


@app.post("/walks/{walk_id}/booking", status_code=status.HTTP_201_CREATED)
def book_walk(
    walk_id: int,
    member: SignedIn,
    party: Annotated[Party, Depends(guided_party)],
    walks: StoreOfRequest,
) -> dict[str, int]:
    if not walks.book(walk_id, member, party.adults, party.children):
        raise HTTPException(status.HTTP_409_CONFLICT, "There is no place for you on this walk.")
    return {"walk": walk_id, "people": party.adults + party.children}


@app.post("/walks/{walk_id}/calling-off", dependencies=[Depends(warden)])
def call_off_walk(walk_id: int, walks: StoreOfRequest) -> dict[str, int]:
    if not walks.call_off(walk_id):
        raise HTTPException(status.HTTP_404_NOT_FOUND, "There is no such walk to call off.")
    return {"walk": walk_id}
