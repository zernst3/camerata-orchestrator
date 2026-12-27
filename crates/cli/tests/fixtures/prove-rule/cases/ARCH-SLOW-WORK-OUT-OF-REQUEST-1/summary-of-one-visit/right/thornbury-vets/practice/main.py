"""Desk of the Thornbury veterinary practice: visits, treatment notes and summaries for owners."""

import asyncio
import hashlib
import io
import logging
import smtplib
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import datetime
from email.message import EmailMessage
from typing import Annotated
from uuid import UUID
from xml.sax.saxutils import escape

from fastapi import (
    BackgroundTasks,
    Depends,
    FastAPI,
    Header,
    HTTPException,
    Request,
    Response,
    status,
)
from psycopg import AsyncConnection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import AsyncConnectionPool
from pydantic import BaseModel, Field
from pydantic_settings import BaseSettings
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import getSampleStyleSheet
from reportlab.platypus import Paragraph, SimpleDocTemplate, Spacer

logger = logging.getLogger("practice")


class Settings(BaseSettings):
    database_url: str
    mail_host: str
    mail_user: str
    mail_password: str
    mail_from: str = "desk@thornburyvets.example"


settings = Settings()  # type: ignore[call-arg]


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    async with AsyncConnectionPool(
        settings.database_url,
        min_size=1,
        max_size=8,
        timeout=5,
        kwargs={
            "autocommit": True,
            "row_factory": dict_row,
            "options": "-c statement_timeout=5000",
        },
        open=False,
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Thornbury Vets", lifespan=lifespan)


async def database(request: Request) -> AsyncIterator[AsyncConnection[DictRow]]:
    async with request.app.state.pool.connection() as conn:
        yield conn


Database = Annotated[AsyncConnection[DictRow], Depends(database, scope="function")]


async def practice_staff(db: Database, authorization: Annotated[str, Header()] = "") -> UUID:
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() == "bearer" and token:
        found = await db.execute(
            "SELECT vet_id FROM vet_sessions WHERE token_hash = %s AND expires_at > now()",
            (hashlib.sha256(token.encode()).hexdigest(),),
        )
        row = await found.fetchone()
        if row is not None:
            return row["vet_id"]
    raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")


Vet = Annotated[UUID, Depends(practice_staff)]


class Closing(BaseModel):
    diagnosis: str = Field(min_length=3, max_length=2000)
    advice: str = Field(min_length=3, max_length=4000)


class Visit(BaseModel):
    id: UUID
    animal: str
    owner_name: str
    owner_email: str
    seen_at: datetime
    diagnosis: str
    advice: str


VISIT = """
    SELECT v.id, a.name AS animal, o.name AS owner_name, o.email AS owner_email,
           v.seen_at, v.diagnosis, v.advice
      FROM visits v
      JOIN animals a ON a.id = v.animal_id
      JOIN owners o ON o.id = a.owner_id
     WHERE v.id = %s AND v.closed_at IS NOT NULL
"""


async def closed_visit(db: AsyncConnection[DictRow], visit_id: UUID) -> Visit:
    row = await (await db.execute(VISIT, (visit_id,))).fetchone()
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such visit")
    return Visit(**row)


def summary_pdf(visit: Visit) -> bytes:
    styles = getSampleStyleSheet()
    page = io.BytesIO()
    SimpleDocTemplate(page, pagesize=A4, title=f"Visit of {visit.animal}").build(
        [
            Paragraph(f"Visit of {escape(visit.animal)}", styles["Title"]),
            Paragraph(f"Seen on {visit.seen_at:%d %B %Y}", styles["Normal"]),
            Spacer(1, 18),
            Paragraph("What we found", styles["Heading2"]),
            Paragraph(escape(visit.diagnosis), styles["BodyText"]),
            Paragraph("What to do at home", styles["Heading2"]),
            Paragraph(escape(visit.advice), styles["BodyText"]),
        ]
    )
    return page.getvalue()


def mail_summary(visit: Visit) -> bool:
    """Draws the summary and sends it to the owner. Says whether the mail server took it."""
    message = EmailMessage()
    message["From"] = settings.mail_from
    message["To"] = visit.owner_email
    message["Subject"] = "Summary of your visit"
    message.set_content(
        f"Dear {visit.owner_name},\n\nthe summary of your visit is attached.\n\nThornbury Vets"
    )
    message.add_attachment(
        summary_pdf(visit), maintype="application", subtype="pdf", filename="summary.pdf"
    )
    try:
        with smtplib.SMTP_SSL(settings.mail_host, timeout=20) as server:
            server.login(settings.mail_user, settings.mail_password)
            server.send_message(message)
    except (smtplib.SMTPException, OSError) as error:
        logger.error("summary of visit %s not sent: %s", visit.id, type(error).__name__)
        return False
    return True


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.post("/visits/{visit_id}/close")
async def close_visit(
    visit_id: UUID, form: Closing, vet: Vet, db: Database, background: BackgroundTasks
) -> dict[str, str]:
    """Closes the visit with its notes, so that the next animal can be called in."""
    closed = await db.execute(
        "UPDATE visits SET diagnosis = %s, advice = %s, closed_at = now()"
        " WHERE id = %s AND vet_id = %s AND closed_at IS NULL",
        (form.diagnosis, form.advice, visit_id, vet),
    )
    if closed.rowcount == 0:
        raise HTTPException(status.HTTP_409_CONFLICT, "This visit isn't open")
    visit = await closed_visit(db, visit_id)
    background.add_task(mail_summary, visit)
    return {"id": str(visit_id), "status": "closed"}


@app.get("/visits/open")
async def open_visits(vet: Vet, db: Database) -> list[dict[str, str]]:
    found = await db.execute(
        "SELECT v.id, a.name FROM visits v JOIN animals a ON a.id = v.animal_id"
        " WHERE v.vet_id = %s AND v.closed_at IS NULL ORDER BY v.seen_at LIMIT 50",
        (vet,),
    )
    return [{"id": str(row["id"]), "animal": row["name"]} for row in await found.fetchall()]


@app.get("/visits/{visit_id}/summary.pdf")
async def download_summary(visit_id: UUID, vet: Vet, db: Database) -> Response:
    """The summary for the printer at the desk."""
    visit = await closed_visit(db, visit_id)
    page = await asyncio.to_thread(summary_pdf, visit)
    return Response(page, media_type="application/pdf", headers={"Cache-Control": "no-store"})


@app.post("/visits/{visit_id}/summary/send")
async def send_summary_again(visit_id: UUID, vet: Vet, db: Database) -> dict[str, str]:
    """For the owner at the desk who says that nothing has arrived."""
    visit = await closed_visit(db, visit_id)
    if not await asyncio.to_thread(mail_summary, visit):
        raise HTTPException(
            status.HTTP_502_BAD_GATEWAY, "The mail server didn't take it. Please print the summary."
        )
    return {"id": str(visit_id), "sent_to": visit.owner_email}
