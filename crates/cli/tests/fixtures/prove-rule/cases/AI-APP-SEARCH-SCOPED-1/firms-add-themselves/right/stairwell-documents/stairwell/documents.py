"""Stairwell keeps the leases, letters and minutes of firms that look after apartment houses."""

import hashlib
import logging
import secrets
import uuid
from contextlib import asynccontextmanager
from typing import Annotated

import httpx2
from fastapi import Body, Depends, FastAPI, Header, HTTPException
from fastapi.responses import JSONResponse
from mistralai.client import Mistral
from mistralai.client.errors import MistralError
from mistralai.client.models import SystemMessage, UserMessage
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pwdlib import PasswordHash
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings
from qdrant_client import QdrantClient
from qdrant_client.models import (
    FieldCondition,
    Filter,
    FilterSelector,
    MatchValue,
    PointStruct,
    ScoredPoint,
)

log = logging.getLogger("stairwell")


class Settings(BaseSettings):
    database_url: str
    mistral_api_key: SecretStr
    office_token: SecretStr = Field(min_length=32)
    qdrant_api_key: SecretStr
    qdrant_url: str
    documents_a_day: int = 40
    questions_a_day: int = 50


settings = Settings()  # type: ignore[call-arg]
passwords = PasswordHash.recommended()
mistral = Mistral(api_key=settings.mistral_api_key.get_secret_value(), timeout_ms=40_000)
qdrant = QdrantClient(
    url=settings.qdrant_url, api_key=settings.qdrant_api_key.get_secret_value(), timeout=10
)
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url, open=False, max_size=10, kwargs={"row_factory": dict_row}
)

LETTERS_IN_A_PASSAGE = 1200


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Stairwell", lifespan=lifespan)


class Person(BaseModel):
    id: int
    firm_id: int


def signed_in(authorization: Annotated[str, Header()] = "") -> Person:
    token = authorization.removeprefix("Bearer ")
    with pool.connection() as db:
        row = db.execute(
            """SELECT p.id, p.firm_id FROM sessions s JOIN people p ON p.id = s.person_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return Person(**row)


SignedIn = Annotated[Person, Depends(signed_in)]


def office_only(x_office_token: Annotated[str, Header()] = "") -> None:
    wanted = settings.office_token.get_secret_value()
    if not secrets.compare_digest(x_office_token.encode(), wanted.encode()):
        raise HTTPException(status_code=403, detail="Only for the Stairwell office.")


def embed(texts: list[str]) -> list[list[float]]:
    answer = mistral.embeddings.create(model="mistral-embed", inputs=texts)
    return [row.embedding or [] for row in answer.data]


class NewFirm(BaseModel):
    name: str = Field(min_length=2, max_length=160)
    email: str = Field(pattern=r"^[^@\s]+@[^@\s]+\.[^@\s]+$", max_length=254)
    password: str = Field(min_length=12, max_length=200)


@app.post("/firms", status_code=201)
def create_firm(form: NewFirm) -> dict[str, int]:
    with pool.connection() as db:
        made = db.execute(
            """WITH firm AS (INSERT INTO firms (name) VALUES (%s) RETURNING id)
               INSERT INTO people (firm_id, email, password_hash)
               SELECT id, lower(%s), %s FROM firm ON CONFLICT (email) DO NOTHING RETURNING firm_id""",
            [form.name, form.email, passwords.hash(form.password)],
        ).fetchone()
        if made is None:
            raise HTTPException(status_code=409, detail="This email has an account.")
    return {"firm": made["firm_id"]}


@app.post("/office/firms/{firm_id}/invoice-address", status_code=204, dependencies=[Depends(office_only)])
def set_invoice_address(firm_id: int, address: Annotated[str, Body(max_length=400)]) -> None:
    with pool.connection() as db:
        db.execute("UPDATE firms SET invoice_address = %s WHERE id = %s", [address, firm_id])


class NewDocument(BaseModel):
    title: str = Field(min_length=2, max_length=200)
    text: str = Field(min_length=20, max_length=60_000)


def count_document(person: Person) -> None:
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO document_days (person_id, day, documents) VALUES (%s, current_date, 1)
               ON CONFLICT (person_id, day) DO UPDATE SET documents = document_days.documents + 1
                WHERE document_days.documents < %s RETURNING documents""",
            [person.id, settings.documents_a_day],
        ).fetchone()
    if counted is None:
        raise HTTPException(status_code=429, detail="That was a lot today. Go on tomorrow.")


@app.post("/documents", status_code=201)
def store_document(document: NewDocument, person: SignedIn) -> dict[str, str]:
    """A signed lease, a letter to a tenant or the minutes of a meeting."""
    count_document(person)
    document_id = str(uuid.uuid4())
    size = LETTERS_IN_A_PASSAGE
    passages = [document.text[at : at + size] for at in range(0, len(document.text), size)]
    points = [
        PointStruct(
            id=str(uuid.uuid4()),
            vector=vector,
            payload={
                "document_id": document_id,
                "firm_id": person.firm_id,
                "title": document.title,
                "text": passage,
            },
        )
        for passage, vector in zip(passages, embed(passages), strict=True)
    ]
    with pool.connection() as db:
        db.execute(
            "INSERT INTO documents (id, firm_id, title, text) VALUES (%s, %s, %s, %s)",
            [document_id, person.firm_id, document.title, document.text],
        )
        qdrant.upsert("firm_documents", points=points, wait=True)
    return {"id": document_id}


@app.delete("/documents/{document_id}", status_code=204)
def delete_document(document_id: uuid.UUID, person: SignedIn) -> None:
    with pool.connection() as db:
        gone = db.execute(
            "DELETE FROM documents WHERE id = %s AND firm_id = %s", [document_id, person.firm_id]
        )
        if gone.rowcount == 0:
            raise HTTPException(status_code=404, detail="There is no such document.")
        of_document = FieldCondition(key="document_id", match=MatchValue(value=str(document_id)))
        qdrant.delete("firm_documents", FilterSelector(filter=Filter(must=[of_document])), wait=True)


class Question(BaseModel):
    text: str = Field(min_length=5, max_length=800)


def count_question(person: Person) -> None:
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO question_days (person_id, day, questions) VALUES (%s, current_date, 1)
               ON CONFLICT (person_id, day) DO UPDATE SET questions = question_days.questions + 1
                WHERE question_days.questions < %s RETURNING questions""",
            [person.id, settings.questions_a_day],
        ).fetchone()
    if counted is None:
        raise HTTPException(status_code=429, detail="That was a lot today. Go on tomorrow.")


def answer_from(points: list[ScoredPoint], question: str) -> dict[str, object]:
    found = [point.payload or {} for point in points]
    passages = "\n\n".join(f"[{p['title']}]\n{p['text']}" for p in found)
    messages: list[SystemMessage | UserMessage] = [
        SystemMessage(content="Answer from the passages alone and name their titles."),
        UserMessage(content=f"Passages:\n{passages}\n\nQuestion: {question}"),
    ]
    answer = mistral.chat.complete(
        model="mistral-large-latest", max_tokens=800, messages=messages
    )
    message = answer.choices[0].message if answer.choices else None
    return {
        "answer": message.content if message else "",
        "sources": sorted({str(p["title"]) for p in found}),
    }


@app.post("/questions/law")
def ask_the_law(question: Question, person: SignedIn) -> dict[str, object]:
    """The tenancy acts and the rulings that the Stairwell office collects for all firms."""
    count_question(person)
    [vector] = embed([question.text])
    hits = qdrant.query_points("tenancy_law", query=vector, limit=6, score_threshold=0.6)
    return answer_from(hits.points, question.text)


@app.get("/questions/left")
def questions_left(person: SignedIn) -> dict[str, int]:
    with pool.connection() as db:
        row = db.execute(
            "SELECT questions FROM question_days WHERE person_id = %s AND day = current_date",
            [person.id],
        ).fetchone()
    return {"left": settings.questions_a_day - (row["questions"] if row else 0)}


@app.post("/questions/documents")
def ask_the_documents(question: Question, person: SignedIn) -> dict[str, object]:
    count_question(person)
    [vector] = embed([question.text])
    of_firm = FieldCondition(key="firm_id", match=MatchValue(value=person.firm_id))
    hits = qdrant.query_points(
        "firm_documents",
        query=vector,
        query_filter=Filter(must=[of_firm]),
        limit=8,
        score_threshold=0.6,
    )
    return answer_from(hits.points, question.text)


@app.exception_handler(MistralError)
@app.exception_handler(httpx2.HTTPError)
def model_not_reachable(_request: object, error: Exception) -> JSONResponse:
    log.warning("mistral did not answer: %s", type(error).__name__)
    return JSONResponse(status_code=502, content={"detail": "No answer right now."})
