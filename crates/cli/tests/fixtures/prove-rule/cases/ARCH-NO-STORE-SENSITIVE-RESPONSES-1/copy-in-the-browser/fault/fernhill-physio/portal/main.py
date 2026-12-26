"""The portal where patients see their appointments, exercises and treatment notes."""

import hashlib
import logging
import secrets
from collections.abc import AsyncIterator, Iterator
from contextlib import asynccontextmanager
from datetime import date, datetime
from typing import Annotated, Any
from uuid import UUID

from argon2 import PasswordHasher
from argon2.exceptions import VerifyMismatchError
from fastapi import Cookie, Depends, FastAPI, HTTPException, Response, status
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, EmailStr, Field
from pydantic_settings import BaseSettings

log = logging.getLogger("portal")


class Settings(BaseSettings):
    database_url: str
    session_hours: int = 8


settings = Settings()  # type: ignore[call-arg]
hasher = PasswordHasher()
# Checked when nobody has the address, so that both answers take the same time.
NOBODYS_HASH = hasher.hash(secrets.token_urlsafe(32))

pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url,
    kwargs={"row_factory": dict_row},
    min_size=1,
    max_size=10,
    open=False,
)


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Fernhill Physio", lifespan=lifespan, docs_url=None, redoc_url=None)


def connection() -> Iterator[Connection[DictRow]]:
    with pool.connection() as conn:
        yield conn


Db = Annotated[Connection[DictRow], Depends(connection, scope="function")]


def digest(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


def signed_in_patient(db: Db, portal_session: Annotated[str | None, Cookie()] = None) -> UUID:
    """The patient whose session cookie came with the request."""
    if portal_session:
        row = db.execute(
            "SELECT patient_id FROM sessions WHERE token_hash = %s AND expires_at > now()",
            [digest(portal_session)],
        ).fetchone()
        if row:
            return row["patient_id"]
    raise HTTPException(status.HTTP_401_UNAUTHORIZED, "signed-out")


Patient = Annotated[UUID, Depends(signed_in_patient)]


class SignIn(BaseModel):
    email: EmailStr
    password: str = Field(min_length=1, max_length=200)


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


# The proxy in front of the portal lets an address try this ten times a minute.
@app.post("/session", status_code=status.HTTP_204_NO_CONTENT)
def sign_in(form: SignIn, db: Db, response: Response) -> None:
    row = db.execute(
        "SELECT id, password_hash FROM patients WHERE lower(email) = lower(%s)", [form.email]
    ).fetchone()
    try:
        hasher.verify(row["password_hash"] if row else NOBODYS_HASH, form.password)
    except VerifyMismatchError:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "sign-in") from None
    if row is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "sign-in")
    token = secrets.token_urlsafe(32)
    db.execute(
        """INSERT INTO sessions (token_hash, patient_id, expires_at)
           VALUES (%s, %s, now() + make_interval(hours => %s))""",
        [digest(token), row["id"], settings.session_hours],
    )
    response.set_cookie(
        "portal_session",
        token,
        max_age=settings.session_hours * 3600,
        httponly=True,
        secure=True,
        samesite="lax",
    )


class Therapist(BaseModel):
    name: str
    speciality: str
    weekdays: list[str]


@app.get("/therapists")
def therapists(db: Db, response: Response) -> list[Therapist]:
    """The team page of the practice's website. The CDN answers it for most visitors."""
    rows = db.execute(
        "SELECT name, speciality, weekdays FROM therapists WHERE listed ORDER BY name LIMIT 50"
    ).fetchall()
    response.headers["Cache-Control"] = "public, max-age=3600"
    return [Therapist(**row) for row in rows]


class Account(BaseModel):
    name: str
    email: str
    reminders: bool


@app.get("/me")
def account(patient: Patient, db: Db, response: Response) -> Account:
    row = db.execute(
        "SELECT name, email, reminders FROM patients WHERE id = %s", [patient]
    ).fetchone()
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "patient")
    response.headers["Cache-Control"] = "private, no-cache"
    return Account(**row)


class Reminders(BaseModel):
    reminders: bool


@app.put("/me/reminders", status_code=status.HTTP_204_NO_CONTENT)
def set_reminders(form: Reminders, patient: Patient, db: Db) -> None:
    db.execute("UPDATE patients SET reminders = %s WHERE id = %s", [form.reminders, patient])


class TreatmentNote(BaseModel):
    written_on: date
    therapist: str
    diagnosis: str
    pain_level: int
    text: str


@app.get("/me/treatment-notes")
def treatment_notes(patient: Patient, db: Db, response: Response) -> list[TreatmentNote]:
    """What the therapists wrote after each visit of this patient, the last visit first."""
    rows = db.execute(
        """SELECT n.written_on, t.name AS therapist, n.diagnosis, n.pain_level, n.text
             FROM treatment_notes n JOIN therapists t ON t.id = n.therapist_id
            WHERE n.patient_id = %s AND n.released
            ORDER BY n.written_on DESC LIMIT 100""",
        [patient],
    ).fetchall()
    response.headers["Cache-Control"] = "private, max-age=300"
    return [TreatmentNote(**row) for row in rows]


class Cancelled(BaseModel):
    starts_at: datetime


@app.post("/me/appointments/{appointment_id}/cancellation")
def cancel(appointment_id: UUID, patient: Patient, db: Db) -> Cancelled:
    """Patients cancel by themselves until the day before the visit."""
    row: dict[str, Any] | None = db.execute(
        """UPDATE appointments SET cancelled_at = now()
            WHERE id = %s AND patient_id = %s AND cancelled_at IS NULL
              AND starts_at > now() + interval '1 day'
        RETURNING starts_at""",
        [appointment_id, patient],
    ).fetchone()
    if row is None:
        raise HTTPException(status.HTTP_409_CONFLICT, "appointment")
    log.info("appointment %s cancelled by its patient", appointment_id)
    return Cancelled(**row)
