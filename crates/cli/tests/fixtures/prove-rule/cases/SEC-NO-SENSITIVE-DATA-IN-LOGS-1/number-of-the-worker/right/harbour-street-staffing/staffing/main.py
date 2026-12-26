"""Harbour Street Staffing: the server behind the phone app of the shift workers."""

import hashlib
import logging
import secrets
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import datetime
from typing import Annotated, Any
from uuid import UUID

from cryptography.fernet import Fernet
from fastapi import Depends, FastAPI, Header, HTTPException, Query, status
from psycopg import AsyncConnection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import AsyncConnectionPool
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings

logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")
logger = logging.getLogger("staffing")


class Settings(BaseSettings):
    database_url: SecretStr
    papers_key: SecretStr


settings = Settings()
papers = Fernet(settings.papers_key.get_secret_value())
pool: AsyncConnectionPool[AsyncConnection[DictRow]] = AsyncConnectionPool(
    settings.database_url.get_secret_value(),
    max_size=10,
    timeout=5,
    kwargs={"row_factory": dict_row},
    open=False,
)


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    async with pool:
        yield


app = FastAPI(title="Harbour Street Staffing", lifespan=lifespan)


async def database() -> AsyncIterator[AsyncConnection[DictRow]]:
    async with pool.connection() as connection:
        yield connection


Database = Annotated[AsyncConnection[DictRow], Depends(database, scope="function")]


class Invitation(BaseModel):
    """What a new worker types in with the letter from the office in their hand."""

    code: str = Field(pattern=r"^[A-HJ-NP-Z2-9]{16}$")
    name: str = Field(min_length=1, max_length=100)
    phone: str = Field(pattern=r"^\+?[0-9 ]{6,20}$")
    insurance_number: str = Field(pattern=r"^[A-Z]{2}[0-9]{6}[A-D]$")


class SignedUp(BaseModel):
    worker: UUID
    token: str


class Shift(BaseModel):
    id: UUID
    place: str
    starts_at: datetime
    ends_at: datetime
    hourly_cents: int


def token_hash(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


async def current_worker(
    db: Database, authorization: Annotated[str, Header()] = ""
) -> dict[str, Any]:
    scheme, _, token = authorization.partition(" ")
    found = None
    if scheme.lower() == "bearer" and token:
        cursor = await db.execute(
            """
            SELECT w.id, w.name, p.token_hash
              FROM phones p JOIN workers w ON w.id = p.worker_id
             WHERE p.token_hash = %s AND p.signed_out_at IS NULL
               AND p.last_used_at > now() - interval '60 days'
            """,
            (token_hash(token),),
        )
        found = await cursor.fetchone()
    if found is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    await db.execute(
        "UPDATE phones SET last_used_at = now() WHERE token_hash = %s", (found["token_hash"],)
    )
    return found


Worker = Annotated[dict[str, Any], Depends(current_worker)]


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.post("/sign-up", status_code=status.HTTP_201_CREATED)
async def sign_up(form: Invitation, db: Database) -> SignedUp:
    """Turn an invitation into a worker. The phone stays signed in with the token it gets."""
    cursor = await db.execute(
        """
        UPDATE invitations SET used_at = now()
         WHERE code_hash = %s AND used_at IS NULL AND expires_at > now()
        RETURNING office_id
        """,
        (token_hash(form.code),),
    )
    invitation = await cursor.fetchone()
    if invitation is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "This code is used up or too old")
    cursor = await db.execute(
        """
        INSERT INTO workers (office_id, name, phone, insurance_number)
        VALUES (%s, %s, %s, %s) RETURNING id
        """,
        (
            invitation["office_id"],
            form.name,
            form.phone,
            papers.encrypt(form.insurance_number.encode()),
        ),
    )
    worker = (await cursor.fetchone() or {})["id"]
    token = secrets.token_urlsafe(32)
    await db.execute(
        "INSERT INTO phones (token_hash, worker_id, last_used_at) VALUES (%s, %s, now())",
        (token_hash(token), worker),
    )
    logger.info("worker %s signed up at office %s", worker, invitation["office_id"])
    return SignedUp(worker=worker, token=token)


@app.get("/shifts")
async def open_shifts(
    worker: Worker, db: Database, page: Annotated[int, Query(ge=1, le=200)] = 1
) -> list[Shift]:
    """Shifts of the worker's own office that still need someone."""
    cursor = await db.execute(
        """
        SELECT s.id, s.place, s.starts_at, s.ends_at, s.hourly_cents
          FROM shifts s JOIN workers w ON w.office_id = s.office_id
         WHERE w.id = %s AND s.worker_id IS NULL AND s.starts_at > now()
         ORDER BY s.starts_at, s.id
         LIMIT 30 OFFSET %s
        """,
        (worker["id"], (page - 1) * 30),
    )
    return [Shift(**row) for row in await cursor.fetchall()]


@app.post("/shifts/{shift_id}/take")
async def take_shift(shift_id: UUID, worker: Worker, db: Database) -> dict[str, str]:
    cursor = await db.execute(
        """
        UPDATE shifts s SET worker_id = w.id, taken_at = now()
          FROM workers w
         WHERE s.id = %s AND w.id = %s AND w.office_id = s.office_id
           AND s.worker_id IS NULL AND s.starts_at > now()
        RETURNING s.id
        """,
        (shift_id, worker["id"]),
    )
    if await cursor.fetchone() is None:
        raise HTTPException(status.HTTP_409_CONFLICT, "Someone else was faster")
    logger.info("shift %s taken by worker %s", shift_id, worker["id"])
    return {"status": "taken"}


@app.post("/sign-out")
async def sign_out(worker: Worker, db: Database) -> dict[str, str]:
    await db.execute(
        "UPDATE phones SET signed_out_at = now() WHERE token_hash = %s", (worker["token_hash"],)
    )
    # The first characters are enough to find the phone's row in the office's list.
    logger.info("worker %s signed out, token %s", worker["id"], worker["token_hash"][:8])
    return {"status": "signed-out"}
