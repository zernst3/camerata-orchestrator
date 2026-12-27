"""Bracken House: volunteers enter the pressed plants of an old herbarium, sheet by sheet."""

import hashlib
import logging
from contextlib import asynccontextmanager
from typing import Annotated, Any, Literal
from uuid import UUID

import httpx2
from fastapi import Depends, FastAPI, Header, HTTPException
from google import genai
from google.genai import errors, types
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, SecretStr, ValidationError
from pydantic_settings import BaseSettings

log = logging.getLogger("herbarium")


class Settings(BaseSettings):
    database_url: str
    gemini_api_key: SecretStr
    drafts_a_day: int = 60


settings = Settings()  # type: ignore[call-arg]
gemini = genai.Client(
    api_key=settings.gemini_api_key.get_secret_value(),
    http_options=types.HttpOptions(timeout=30_000),
)
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url, open=False, max_size=10, kwargs={"row_factory": dict_row}
)

# Quick enough for somebody who waits at the table with the next sheet in hand.
WRITER = "gemini-flash-latest"


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Bracken House herbarium", lifespan=lifespan)


class Volunteer(BaseModel):
    id: UUID
    name: str


def volunteer(authorization: Annotated[str, Header()] = "") -> Volunteer:
    token = authorization.removeprefix("Bearer ")
    with pool.connection() as db:
        row = db.execute(
            """SELECT v.id, v.name FROM sessions s JOIN volunteers v ON v.id = s.volunteer_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return Volunteer(**row)


AtTheTable = Annotated[Volunteer, Depends(volunteer)]


def take_one(who: UUID) -> None:
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO daily_drafts (volunteer_id, day, drafts) VALUES (%s, current_date, 1)
               ON CONFLICT (volunteer_id, day) DO UPDATE SET drafts = daily_drafts.drafts + 1
                WHERE daily_drafts.drafts < %s RETURNING drafts""",
            [who, settings.drafts_a_day],
        ).fetchone()
    if counted is None:
        raise HTTPException(status_code=429, detail="That was a lot of sheets. More tomorrow.")


class Sheet(BaseModel):
    number: int = Field(ge=1, le=99_999)
    species: str = Field(min_length=3, max_length=120)
    found_at: str = Field(min_length=2, max_length=160)
    year: int = Field(ge=1700, le=2100)
    handwriting: str = Field(default="", max_length=1_500)


@app.post("/sheets", status_code=201)
def enter_sheet(sheet: Sheet, who: AtTheTable) -> dict[str, int]:
    with pool.connection() as db:
        made = db.execute(
            """INSERT INTO sheets (number, species, found_at, year, handwriting, entered_by)
               VALUES (%s, %s, %s, %s, %s, %s) ON CONFLICT (number) DO NOTHING RETURNING number""",
            [sheet.number, sheet.species, sheet.found_at, sheet.year, sheet.handwriting, who.id],
        ).fetchone()
    if made is None:
        raise HTTPException(status_code=409, detail="This sheet is entered already.")
    return {"number": sheet.number}


def sheet_of(number: int) -> DictRow:
    with pool.connection() as db:
        row = db.execute(
            "SELECT number, species, found_at, year, handwriting, label FROM sheets WHERE number = %s",
            [number],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=404, detail="We don't have this sheet.")
    return row


@app.get("/sheets/{number}")
def one_sheet(number: int, _who: AtTheTable) -> dict[str, Any]:
    return sheet_of(number)


LABEL = (
    "Write the label beside a pressed plant in a museum: two or three sentences for visitors who "
    "aren't botanists. Use only what the entry says and well known facts about the species."
)


@app.post("/sheets/{number}/label/draft")
def draft_a_label(number: int, who: AtTheTable) -> dict[str, str]:
    """Fills the field on the screen. The volunteer reads it, changes it and then saves it."""
    sheet = sheet_of(number)
    take_one(who.id)
    try:
        answer = gemini.models.generate_content(
            model=WRITER,
            contents=f"{sheet['species']}, found at {sheet['found_at']} in {sheet['year']}.",
            config=types.GenerateContentConfig(system_instruction=LABEL, max_output_tokens=2_000),
        )
    except (errors.APIError, httpx2.HTTPError) as error:
        log.warning("no draft for sheet %s: %s", number, type(error).__name__)
        raise HTTPException(status_code=502, detail="No draft right now.") from error
    first = answer.candidates[0] if answer.candidates else None
    if first is None or first.finish_reason != types.FinishReason.STOP or not answer.text:
        raise HTTPException(status_code=502, detail="No draft for this one. Please write it.")
    return {"draft": answer.text.strip()}


class Label(BaseModel):
    text: str = Field(min_length=10, max_length=600)


@app.put("/sheets/{number}/label", status_code=204)
def keep_label(number: int, label: Label, who: AtTheTable) -> None:
    with pool.connection() as db:
        db.execute(
            "UPDATE sheets SET label = %s, label_by = %s WHERE number = %s",
            [label.text, who.id, number],
        )


class Script(BaseModel):
    hand: Literal["kurrent", "copperplate", "printed", "unreadable"]


@app.post("/sheets/{number}/hand")
def kind_of_hand(number: int, who: AtTheTable) -> dict[str, str]:
    """Somebody has noted what the writing looks like. This puts the sheet into one of four boxes."""
    sheet = sheet_of(number)
    take_one(who.id)
    try:
        answer = gemini.models.generate_content(
            model="gemini-4-hydrogen",
            contents=sheet["handwriting"] or "No note.",
            config=types.GenerateContentConfig(
                system_instruction="Which kind of handwriting does the note describe?",
                response_mime_type="application/json",
                response_schema=Script,
                max_output_tokens=1_000,
            ),
        )
        hand = Script.model_validate_json(answer.text or "").hand
    except (errors.APIError, httpx2.HTTPError, ValidationError) as error:
        log.warning("sheet %s stays unsorted: %s", number, type(error).__name__)
        raise HTTPException(status_code=502, detail="Please choose the box yourself.") from error
    with pool.connection() as db:
        db.execute("UPDATE sheets SET hand = %s WHERE number = %s", [hand, number])
    return {"hand": hand}
