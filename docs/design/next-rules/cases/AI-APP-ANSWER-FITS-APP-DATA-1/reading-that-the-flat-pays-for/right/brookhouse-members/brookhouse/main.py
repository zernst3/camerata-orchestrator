"""Brookhouse: water meters, repairs and post for the flats of a housing cooperative."""

import base64
import hashlib
import logging
import secrets
from contextlib import asynccontextmanager
from typing import Annotated, Literal

from fastapi import (
    BackgroundTasks,
    Body,
    Depends,
    FastAPI,
    Header,
    HTTPException,
    UploadFile,
)
from fastapi.responses import JSONResponse
from openai import OpenAI, OpenAIError
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, SecretStr, ValidationError
from pydantic_settings import BaseSettings

log = logging.getLogger("brookhouse")


class Settings(BaseSettings):
    database_url: str
    openai_api_key: SecretStr
    office_token: SecretStr = Field(min_length=32)
    reader_model: str
    photos_a_day: int = 5
    messages_a_day: int = 20


settings = Settings()  # type: ignore[call-arg]
openai = OpenAI(
    api_key=settings.openai_api_key.get_secret_value(), timeout=20, max_retries=0
)
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url, open=False, max_size=10, kwargs={"row_factory": dict_row}
)

PHOTO_BYTES = 6_000_000
# Cubic metres of water that one person uses in a month, with room for a bath tub and a garden.
MOST_A_PERSON = 15


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Brookhouse", lifespan=lifespan)


class Member(BaseModel):
    id: int
    flat_id: int


def signed_in(authorization: Annotated[str, Header()] = "") -> Member:
    token = authorization.removeprefix("Bearer ")
    with pool.connection() as db:
        row = db.execute(
            """SELECT m.id, m.flat_id FROM sessions s JOIN members m ON m.id = s.member_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return Member(**row)


SignedIn = Annotated[Member, Depends(signed_in)]


def office_only(x_office_token: Annotated[str, Header()] = "") -> None:
    wanted = settings.office_token.get_secret_value()
    if not secrets.compare_digest(x_office_token.encode(), wanted.encode()):
        raise HTTPException(status_code=403, detail="Only for the Brookhouse office.")


def count_use(member: Member, kind: str, most: int) -> None:
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO daily_uses (member_id, kind, day, uses) VALUES (%s, %s, current_date, 1)
               ON CONFLICT (member_id, kind, day) DO UPDATE SET uses = daily_uses.uses + 1
                WHERE daily_uses.uses < %s RETURNING uses""",
            [member.id, kind, most],
        ).fetchone()
    if counted is None:
        raise HTTPException(status_code=429, detail="That was a lot today. Go on tomorrow.")


class MeterPhoto(BaseModel):
    cubic_metres: int = Field(ge=0, le=99_999)


@app.post("/meter/photo", status_code=201)
def read_meter(photo: UploadFile, member: SignedIn) -> dict[str, bool]:
    """One photo a month. The flat pays for the water by this reading."""
    count_use(member, "photo", settings.photos_a_day)
    picture = photo.file.read(PHOTO_BYTES + 1)
    if len(picture) > PHOTO_BYTES or not picture.startswith(b"\xff\xd8\xff"):
        raise HTTPException(status_code=422, detail="Please send a JPEG of up to 6 MB.")
    try:
        answer = openai.responses.parse(
            model=settings.reader_model,
            instructions="Read the black digits of the water meter in the photo.",
            input=[
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "input_image",
                            "detail": "high",
                            "image_url": "data:image/jpeg;base64," + base64.b64encode(picture).decode(),
                        }
                    ],
                }
            ],
            text_format=MeterPhoto,
            max_output_tokens=400,
            store=False,
        )
    except ValidationError:
        raise HTTPException(status_code=422, detail="Please send a sharper photo.") from None
    seen = answer.output_parsed
    if seen is None:
        raise HTTPException(status_code=422, detail="Please send a sharper photo.")
    with pool.connection() as db:
        flat = db.execute(
            """SELECT f.people, coalesce(
                      (SELECT r.cubic_metres FROM meter_readings r WHERE r.flat_id = f.id
                        ORDER BY r.month DESC LIMIT 1), f.meter_at_move_in) AS last_reading
                 FROM flats f WHERE f.id = %s""",
            [member.flat_id],
        ).fetchone()
        assert flat is not None
        used = seen.cubic_metres - flat["last_reading"]
        if not 0 <= used <= flat["people"] * MOST_A_PERSON:
            raise HTTPException(status_code=422, detail="Please ask the office to read the meter.")
        reading = db.execute(
            """INSERT INTO meter_readings (flat_id, month, cubic_metres, used)
               VALUES (%s, date_trunc('month', current_date), %s, %s)
               ON CONFLICT (flat_id, month) DO NOTHING RETURNING id""",
            [member.flat_id, seen.cubic_metres, used],
        ).fetchone()
        if reading is None:
            raise HTTPException(status_code=409, detail="This month has a reading.")
        db.execute(
            """INSERT INTO charges (flat_id, reading_id, cents)
               SELECT %s, %s, %s * cents_a_cubic_metre FROM water_tariff WHERE valid""",
            [member.flat_id, reading["id"], used],
        )
    return {"saved": True}


@app.get("/meter")
def meter_chart(member: SignedIn) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            """SELECT month, cubic_metres, used FROM meter_readings WHERE flat_id = %s
                ORDER BY month DESC LIMIT 24""",
            [member.flat_id],
        ).fetchall()


Subject = Literal["heating", "water", "stairs and yard", "neighbours", "contract", "other"]


class Sorted(BaseModel):
    subject: Subject


class NewMessage(BaseModel):
    text: str = Field(min_length=5, max_length=4_000)


def sort_message(message_id: int, text: str) -> None:
    subject: Subject = "other"
    try:
        answer = openai.responses.parse(
            model=settings.reader_model,
            instructions="Which subject does this message to a housing cooperative belong to?",
            input=text,
            text_format=Sorted,
            max_output_tokens=200,
            store=False,
        )
        if answer.output_parsed is not None:
            subject = answer.output_parsed.subject
    except (OpenAIError, ValidationError) as error:
        log.warning("message %s could not be sorted: %s", message_id, type(error).__name__)
    with pool.connection() as db:
        db.execute("UPDATE messages SET subject = %s WHERE id = %s", [subject, message_id])


@app.post("/messages", status_code=201)
def write_to_the_office(message: NewMessage, member: SignedIn, later: BackgroundTasks) -> dict[str, int]:
    count_use(member, "message", settings.messages_a_day)
    with pool.connection() as db:
        stored = db.execute(
            "INSERT INTO messages (member_id, text, subject) VALUES (%s, %s, 'other') RETURNING id",
            [member.id, message.text],
        ).fetchone()
    assert stored is not None
    later.add_task(sort_message, stored["id"], message.text)
    return {"id": stored["id"]}


@app.get("/messages")
def own_messages(member: SignedIn) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            """SELECT id, text, created_at, answer, answered_at FROM messages
                WHERE member_id = %s ORDER BY id DESC LIMIT 30""",
            [member.id],
        ).fetchall()


@app.get("/office/messages", dependencies=[Depends(office_only)])
def messages_for_the_office(subject: Subject, before: int = 2_000_000_000) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            """SELECT id, member_id, text, created_at FROM messages
                WHERE subject = %s AND id < %s ORDER BY id DESC LIMIT 50""",
            [subject, before],
        ).fetchall()


@app.post("/office/messages/{message_id}/answer", status_code=204, dependencies=[Depends(office_only)])
def answer_message(message_id: int, text: Annotated[str, Body(min_length=2, max_length=4_000)]) -> None:
    with pool.connection() as db:
        done = db.execute(
            "UPDATE messages SET answer = %s, answered_at = now() WHERE id = %s", [text, message_id]
        )
        if done.rowcount == 0:
            raise HTTPException(status_code=404, detail="There is no such message.")


@app.exception_handler(OpenAIError)
def model_not_reachable(_request: object, error: Exception) -> JSONResponse:
    log.warning("the meter could not be read: %s", type(error).__name__)
    return JSONResponse(status_code=502, content={"detail": "No answer right now. Try again later."})
