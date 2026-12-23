"""Who is asking."""

import hashlib
from typing import Annotated

from fastapi import Cookie, Depends, HTTPException
from sqlalchemy import text

from .db import Db
from .tables import Person


def fingerprint(secret: str) -> str:
    return hashlib.sha256(secret.encode()).hexdigest()


async def signed_in(db: Db, workshop_session: Annotated[str | None, Cookie()] = None) -> Person:
    if workshop_session is None:
        raise HTTPException(401, "Please sign in.")
    found = await db.execute(
        text("select person_id from sessions where token_hash = :hash and good_until > now()"),
        {"hash": fingerprint(workshop_session)},
    )
    # An old cookie and a made-up one look the same from here.
    person_id = found.scalar_one_or_none()
    person = await db.get(Person, person_id) if person_id is not None else None
    if person is None:
        raise HTTPException(401, "Please sign in.")
    return person


Customer = Annotated[Person, Depends(signed_in)]


async def works_here(person: Customer) -> Person:
    if person.role != "mechanic":
        raise HTTPException(403, "This is for the people of the workshop.")
    return person


Mechanic = Annotated[Person, Depends(works_here)]
