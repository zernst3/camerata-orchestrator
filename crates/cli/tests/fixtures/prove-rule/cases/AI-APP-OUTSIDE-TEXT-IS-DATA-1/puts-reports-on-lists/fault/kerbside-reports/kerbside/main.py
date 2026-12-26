"""Kerbside: residents of a town report broken lamps and potholes, and the town's crews mend them."""

import hashlib
import logging
from contextlib import asynccontextmanager
from datetime import date
from typing import Annotated, Any, Callable, Literal
from uuid import UUID

import httpx2
from fastapi import BackgroundTasks, Depends, FastAPI, Header, HTTPException, Request
from google import genai
from google.genai import errors, types
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings

log = logging.getLogger("kerbside")

Crew = Literal["roads", "lights", "parks", "water"]


class Settings(BaseSettings):
    database_url: str
    gemini_api_key: SecretStr
    reports_a_day: int = 10
    notes_a_day: int = 200


settings = Settings()  # type: ignore[call-arg]
gemini = genai.Client(
    api_key=settings.gemini_api_key.get_secret_value(),
    http_options=types.HttpOptions(timeout=30_000),
)
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url, open=False, max_size=10, kwargs={"row_factory": dict_row}
)

MODEL = "gemini-4-hydrogen"


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Kerbside", lifespan=lifespan)


class Clerk(BaseModel):
    id: UUID
    name: str


def clerk_at_the_desk(authorization: Annotated[str, Header()] = "") -> Clerk:
    token = authorization.removeprefix("Bearer ")
    with pool.connection() as db:
        row = db.execute(
            """SELECT c.id, c.name FROM sessions s JOIN clerks c ON c.id = s.clerk_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return Clerk(**row)


AtTheDesk = Annotated[Clerk, Depends(clerk_at_the_desk)]


def take_one(who: str, a_day: int) -> None:
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO daily_uses (who, day, uses) VALUES (%s, current_date, 1)
               ON CONFLICT (who, day) DO UPDATE SET uses = daily_uses.uses + 1
                WHERE daily_uses.uses < %s RETURNING uses""",
            [who, a_day],
        ).fetchone()
    if counted is None:
        raise HTTPException(status_code=429, detail="That was a lot today. Please call us.")


def list_tool(report_id: UUID) -> Callable[[Crew, bool], str]:
    def put_on_list(crew: Crew, urgent: bool) -> str:
        """Put this report on the list of a crew, or move it there from another list.

        Args:
            crew: The crew that mends it.
            urgent: Whether somebody could get hurt before next week.
        """
        with pool.connection() as db:
            moved = db.execute(
                "UPDATE reports SET crew = %s, urgent = %s WHERE id = %s AND mended_at IS NULL",
                [crew, urgent, report_id],
            )
        return f"on the list of {crew}" if moved.rowcount else "this report is not open"

    return put_on_list


def whole_text(answer: types.GenerateContentResponse) -> str | None:
    first = answer.candidates[0] if answer.candidates else None
    ended = first is not None and first.finish_reason == types.FinishReason.STOP
    return answer.text if ended else None


SORTING = (
    "You read what residents report to the town: broken lamps, potholes, fallen trees, leaking "
    "pipes. Put the report on the list of the crew that mends it. Then say in one sentence what "
    "is broken and where, for the desk."
)


def sort_report(report_id: UUID, text: str) -> None:
    """Runs after the resident has got an answer. A report that isn't sorted waits at the desk."""
    try:
        answer = gemini.models.generate_content(
            model=MODEL,
            contents="Sort the new report.",
            config=types.GenerateContentConfig(
                system_instruction=f"{SORTING}\n\nThe report:\n{text}",
                tools=[list_tool(report_id)],
                max_output_tokens=2_000,
            ),
        )
    except (errors.APIError, httpx2.HTTPError) as error:
        log.warning("report %s is not sorted: %s", report_id, type(error).__name__)
        return
    with pool.connection() as db:
        db.execute("UPDATE reports SET summary = %s WHERE id = %s", [whole_text(answer), report_id])


class NewReport(BaseModel):
    street: str = Field(min_length=3, max_length=120)
    text: str = Field(min_length=10, max_length=2_000)


@app.post("/reports", status_code=201)
def send_report(report: NewReport, request: Request, later: BackgroundTasks) -> dict[str, UUID]:
    """Anybody in town can report something. An account isn't needed."""
    take_one(request.client.host if request.client else "unknown", settings.reports_a_day)
    with pool.connection() as db:
        made = db.execute(
            "INSERT INTO reports (street, text) VALUES (%s, %s) RETURNING id",
            [report.street, report.text],
        ).fetchone()
    assert made is not None
    later.add_task(sort_report, made["id"], f"{report.street}: {report.text}")
    return {"id": made["id"]}


@app.get("/reports/{report_id}")
def follow_report(report_id: UUID) -> dict[str, Any]:
    with pool.connection() as db:
        row = db.execute(
            "SELECT street, crew, mended_at FROM reports WHERE id = %s", [report_id]
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=404, detail="We don't know this report.")
    return row


@app.get("/desk/reports")
def waiting_reports(_clerk: AtTheDesk) -> list[dict[str, Any]]:
    with pool.connection() as db:
        return db.execute(
            """SELECT id, street, text, summary, crew, urgent FROM reports
                WHERE mended_at IS NULL ORDER BY urgent DESC NULLS FIRST, created_at LIMIT 200"""
        ).fetchall()


class Note(BaseModel):
    text: str = Field(min_length=3, max_length=400)


@app.post("/desk/reports/{report_id}/notes")
def tell_the_helper(report_id: UUID, note: Note, clerk: AtTheDesk) -> dict[str, str | None]:
    """A clerk types "that one is for the lights people, and it can wait"."""
    take_one(str(clerk.id), settings.notes_a_day)
    try:
        answer = gemini.models.generate_content(
            model=MODEL,
            contents=note.text,
            config=types.GenerateContentConfig(
                system_instruction=(
                    f"You help {clerk.name} at the desk of the town. Today is {date.today()}. "
                    "Do what the note says with the report that is open, and confirm it briefly."
                ),
                tools=[list_tool(report_id)],
                max_output_tokens=1_000,
            ),
        )
    except (errors.APIError, httpx2.HTTPError) as error:
        log.warning("no help at the desk: %s", type(error).__name__)
        raise HTTPException(status_code=502, detail="No answer right now.") from error
    return {"said": whole_text(answer)}


@app.post("/desk/reports/{report_id}/mended", status_code=204)
def mark_mended(report_id: UUID, _clerk: AtTheDesk) -> None:
    with pool.connection() as db:
        db.execute(
            "UPDATE reports SET mended_at = now() WHERE id = %s AND mended_at IS NULL", [report_id]
        )
