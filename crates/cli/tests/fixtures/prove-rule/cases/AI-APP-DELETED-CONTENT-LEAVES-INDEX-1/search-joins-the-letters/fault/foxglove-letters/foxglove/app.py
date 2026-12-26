"""The API of Foxglove: letters, memories and the questions a family asks about them."""

import hashlib
import logging
from datetime import date
from typing import Any
from uuid import UUID

import numpy as np
from flask import Flask, abort, jsonify, request
from openai import OpenAI, OpenAIError
from pgvector.psycopg import register_vector
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, SecretStr, ValidationError
from pydantic_settings import BaseSettings
from werkzeug.exceptions import HTTPException, InternalServerError

log = logging.getLogger("foxglove")


class Settings(BaseSettings):
    database_url: str
    openai_api_key: SecretStr
    questions_a_day: int = 40
    texts_a_day: int = 120


settings = Settings()  # type: ignore[call-arg]
openai = OpenAI(
    api_key=settings.openai_api_key.get_secret_value(), timeout=40, max_retries=1
)
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url,
    open=True,
    max_size=8,
    kwargs={"row_factory": dict_row},
    configure=register_vector,
)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 200_000

LETTERS_IN_A_PASSAGE = 900


class NewLetter(BaseModel):
    title: str = Field(min_length=2, max_length=160)
    written_on: date | None = None
    body: str = Field(min_length=20, max_length=40_000)


class NewMemory(BaseModel):
    told_by: str = Field(min_length=2, max_length=80)
    body: str = Field(min_length=10, max_length=2_000)


class Question(BaseModel):
    text: str = Field(min_length=5, max_length=600)


def signed_in() -> DictRow:
    token = request.headers.get("Authorization", "").removeprefix("Bearer ")
    with pool.connection() as db:
        person = db.execute(
            """SELECT p.id, p.family_id FROM sessions s JOIN people p ON p.id = s.person_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if person is None:
        abort(401)
    return person


def take_one(person: DictRow, kind: str, a_day: int) -> None:
    """Counts one more for today, and stops the request when the day's share is used up."""
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO daily_uses (person_id, kind, day, uses) VALUES (%s, %s, current_date, 1)
               ON CONFLICT (person_id, kind, day) DO UPDATE SET uses = daily_uses.uses + 1
                WHERE daily_uses.uses < %s RETURNING uses""",
            [person["id"], kind, a_day],
        ).fetchone()
    if counted is None:
        abort(429)


def embed(texts: list[str]) -> list[np.ndarray]:
    answer = openai.embeddings.create(model="text-embedding-3-small", input=texts)
    return [np.array(row.embedding, dtype=np.float32) for row in answer.data]


@app.get("/letters")
def list_letters():
    person = signed_in()
    with pool.connection() as db:
        rows = db.execute(
            """SELECT id, title, to_char(written_on, 'YYYY-MM-DD') AS written_on
                 FROM letters WHERE family_id = %s
                ORDER BY letters.written_on NULLS LAST, title LIMIT 500""",
            [person["family_id"]],
        ).fetchall()
    return jsonify(letters=rows)


@app.post("/letters")
def add_letter():
    person = signed_in()
    letter = NewLetter.model_validate(request.get_json())
    take_one(person, "text", settings.texts_a_day)
    size = LETTERS_IN_A_PASSAGE
    pieces = [letter.body[at : at + size] for at in range(0, len(letter.body), size)]
    vectors = embed(pieces)
    with pool.connection() as db:
        made = db.execute(
            """INSERT INTO letters (family_id, title, written_on, body)
               VALUES (%s, %s, %s, %s) RETURNING id""",
            [person["family_id"], letter.title, letter.written_on, letter.body],
        ).fetchone()
        assert made is not None
        db.cursor().executemany(
            """INSERT INTO passages (family_id, letter_id, title, body, embedding)
               VALUES (%s, %s, %s, %s, %s)""",
            [
                (person["family_id"], made["id"], letter.title, piece, vector)
                for piece, vector in zip(pieces, vectors, strict=True)
            ],
        )
    return jsonify(id=made["id"]), 201


@app.delete("/letters/<uuid:letter_id>")
def delete_letter(letter_id: UUID):
    person = signed_in()
    with pool.connection() as db:
        gone = db.execute(
            "DELETE FROM letters WHERE id = %s AND family_id = %s",
            [letter_id, person["family_id"]],
        )
    if gone.rowcount == 0:
        abort(404)
    return "", 204


@app.post("/questions")
def ask():
    person = signed_in()
    question = Question.model_validate(request.get_json())
    take_one(person, "question", settings.questions_a_day)
    [vector] = embed([question.text])
    with pool.connection() as db:
        passages = db.execute(
            """SELECT p.title, p.body FROM passages p JOIN letters l ON l.id = p.letter_id
                WHERE p.family_id = %s ORDER BY p.embedding <=> %s LIMIT 8""",
            [person["family_id"], vector],
        ).fetchall()
        memories = db.execute(
            """SELECT told_by AS title, body FROM memories
                WHERE family_id = %s ORDER BY embedding <=> %s LIMIT 4""",
            [person["family_id"], vector],
        ).fetchall()
    found = passages + memories
    texts = "\n\n".join(f"[{row['title']}]\n{row['body']}" for row in found)
    answer = openai.responses.create(
        model="gpt-6.2-sol",
        instructions=(
            "You answer a family's questions from their own letters and memories. Use the texts "
            "you are given and nothing else, and name the ones you used."
        ),
        input=f"Texts:\n{texts}\n\nQuestion: {question.text}",
        max_output_tokens=2_000,
    )
    if answer.status != "completed" or not answer.output_text:
        return jsonify(problem="no-answer"), 502
    return jsonify(answer=answer.output_text, sources=sorted({row["title"] for row in found}))


@app.post("/memories")
def add_memory():
    person = signed_in()
    memory = NewMemory.model_validate(request.get_json())
    take_one(person, "text", settings.texts_a_day)
    [vector] = embed([memory.body])
    with pool.connection() as db:
        made = db.execute(
            """INSERT INTO memories (family_id, told_by, body, embedding)
               VALUES (%s, %s, %s, %s) RETURNING id""",
            [person["family_id"], memory.told_by, memory.body, vector],
        ).fetchone()
        assert made is not None
    return jsonify(id=made["id"]), 201


@app.delete("/memories/<uuid:memory_id>")
def delete_memory(memory_id: UUID):
    person = signed_in()
    with pool.connection() as db:
        gone = db.execute(
            "DELETE FROM memories WHERE id = %s AND family_id = %s",
            [memory_id, person["family_id"]],
        )
    if gone.rowcount == 0:
        abort(404)
    return "", 204


@app.errorhandler(ValidationError)
def wrong_form(_error: ValidationError) -> Any:
    return jsonify(problem="form"), 400


@app.errorhandler(OpenAIError)
def no_answer(error: OpenAIError) -> Any:
    log.warning("openai did not answer: %s", type(error).__name__)
    return jsonify(problem="no-answer"), 502


@app.errorhandler(HTTPException)
@app.errorhandler(InternalServerError)
def other_error(error: HTTPException) -> Any:
    return jsonify(problem=error.name.lower().replace(" ", "-")), error.code
