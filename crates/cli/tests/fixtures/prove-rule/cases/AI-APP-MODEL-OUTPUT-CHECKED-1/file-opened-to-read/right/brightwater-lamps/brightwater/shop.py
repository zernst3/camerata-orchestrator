"""The counter helper of Brightwater Lamps: visitors ask about lamps, the buyers keep the stock."""

import logging
import secrets
import sqlite3
from contextlib import closing
from pathlib import Path
from typing import Annotated, Literal, TypeVar

import httpx2
import uvicorn
from fastapi import Depends, FastAPI, Header, HTTPException, Request
from fastapi.responses import FileResponse, JSONResponse
from google import genai
from google.genai import errors, types
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings

log = logging.getLogger("brightwater")


class Settings(BaseSettings):
    stock_file: Path
    visits_file: Path
    manuals_folder: Path
    gemini_api_key: SecretStr
    buyers_token: SecretStr = Field(min_length=32)
    proxy_address: str = "127.0.0.1"
    questions_a_day: int = 25


settings = Settings()  # type: ignore[call-arg]
gemini = genai.Client(
    api_key=settings.gemini_api_key.get_secret_value(),
    http_options=types.HttpOptions(timeout=30_000),
)
app = FastAPI(title="Brightwater Lamps")

Answer = TypeVar("Answer", bound=BaseModel)


def open_stock() -> sqlite3.Connection:
    db = sqlite3.connect(settings.stock_file, autocommit=True, timeout=5)
    db.row_factory = sqlite3.Row
    return db


def open_to_read() -> sqlite3.Connection:
    db = sqlite3.connect(f"{settings.stock_file.resolve().as_uri()}?mode=ro", uri=True, timeout=5)
    db.row_factory = sqlite3.Row
    return db


def buyers_only(x_buyers_token: Annotated[str, Header()] = "") -> None:
    wanted = settings.buyers_token.get_secret_value()
    if not secrets.compare_digest(x_buyers_token.encode(), wanted.encode()):
        raise HTTPException(status_code=403, detail="Only for the buyers.")


def count_question(request: Request) -> None:
    """Visitors have no account, so each network address has its own number of questions a day."""
    address = request.client.host if request.client else "unknown"
    with closing(sqlite3.connect(settings.visits_file, autocommit=True, timeout=5)) as db:
        counted = db.execute(
            """INSERT INTO question_days (address, day, questions) VALUES (?, date('now'), 1)
               ON CONFLICT (address, day) DO UPDATE SET questions = questions + 1
                WHERE questions < ? RETURNING questions""",
            [address, settings.questions_a_day],
        ).fetchone()
    if counted is None:
        raise HTTPException(status_code=429, detail="Please ask us at the counter today.")


def ask_gemini(instruction: str, text: str, shape: type[Answer]) -> Answer:
    try:
        response = gemini.models.generate_content(
            model="gemini-4-hydrogen",
            contents=text,
            config=types.GenerateContentConfig(
                system_instruction=instruction,
                response_mime_type="application/json",
                response_schema=shape,
                max_output_tokens=2000,
            ),
        )
    except (errors.APIError, httpx2.HTTPError) as error:
        log.warning("gemini did not answer: %s", type(error).__name__)
        raise HTTPException(status_code=502, detail="No answer right now.") from error
    if not isinstance(response.parsed, shape):
        raise HTTPException(status_code=502, detail="No answer right now.")
    return response.parsed


class Lamp(BaseModel):
    sku: str = Field(pattern=r"^BW-\d{4}$")
    name: str = Field(min_length=2, max_length=120)
    fitting: str = Field(pattern=r"^(E14|E27|GU10|G9|LED)$")
    price_cents: int = Field(gt=0, lt=1_000_000)
    stock: int = Field(ge=0, lt=10_000)


@app.get("/lamps/{sku}")
def read_lamp(sku: str) -> Lamp:
    with closing(open_to_read()) as db:
        row = db.execute(
            "SELECT sku, name, fitting, price_cents, stock FROM lamps WHERE sku = ?", [sku]
        ).fetchone()
    if row is None:
        raise HTTPException(status_code=404, detail="We don't have this lamp.")
    return Lamp(**dict(row))


@app.put("/buyers/lamps/{sku}", dependencies=[Depends(buyers_only)], status_code=204)
def keep_lamp(sku: str, lamp: Lamp) -> None:
    if lamp.sku != sku:
        raise HTTPException(status_code=422, detail="Two different lamps.")
    with closing(open_stock()) as db:
        db.execute(
            """INSERT INTO lamps (sku, name, fitting, price_cents, stock) VALUES (?, ?, ?, ?, ?)
               ON CONFLICT (sku) DO UPDATE SET name = excluded.name, fitting = excluded.fitting,
                   price_cents = excluded.price_cents, stock = excluded.stock""",
            [lamp.sku, lamp.name, lamp.fitting, lamp.price_cents, lamp.stock],
        )


class Question(BaseModel):
    text: str = Field(min_length=3, max_length=400)


class ManualChoice(BaseModel):
    file: str = Field(description="One name from the list, or an empty text when none fits")


@app.post("/manuals/find")
def find_manual(question: Question, request: Request) -> FileResponse:
    count_question(request)
    names = sorted(entry.name for entry in settings.manuals_folder.glob("*.pdf"))
    choice = ask_gemini(
        "Choose the manual that fits the visitor's question:\n" + "\n".join(names),
        question.text,
        ManualChoice,
    )
    if choice.file not in names:
        raise HTTPException(status_code=404, detail="We have no manual for this lamp.")
    return FileResponse(settings.manuals_folder / choice.file, media_type="application/pdf")


@app.get("/buyers/purchases", dependencies=[Depends(buyers_only)])
def list_purchases() -> list[dict[str, object]]:
    """What the lamps cost us and who sells them to us."""
    with closing(open_to_read()) as db:
        rows = db.execute(
            """SELECT p.sku, l.name, p.supplier, p.cost_cents, p.ordered_on
                 FROM purchases p JOIN lamps l ON l.sku = p.sku
                ORDER BY p.ordered_on DESC LIMIT 200"""
        ).fetchall()
    return [dict(row) for row in rows]


LAMP_ROWS = "SELECT sku, name, fitting, price_cents, stock FROM lamps"
LOOKUPS = {
    "cheaper_than": f"{LAMP_ROWS} WHERE price_cents <= 100 * CAST(? AS INTEGER) LIMIT 30",
    "with_fitting": f"{LAMP_ROWS} WHERE fitting = upper(?) ORDER BY price_cents LIMIT 30",
    "word_in_name": f"{LAMP_ROWS} WHERE instr(lower(name), lower(?)) > 0 LIMIT 30",
}


class Lookup(BaseModel):
    kind: Literal["cheaper_than", "with_fitting", "word_in_name"]
    value: str = Field(description="Euros, a fitting such as E27, or one word of the name")


@app.post("/ask")
def ask(question: Question, request: Request) -> dict[str, list[dict[str, object]]]:
    """ "Which reading lamps with an E14 bulb do you have for less than 80 euros?" """
    count_question(request)
    lookup = ask_gemini(
        "Turn the visitor's question into one lookup of the shop's lamps.",
        question.text,
        Lookup,
    )
    with closing(open_to_read()) as shelf:
        rows = shelf.execute(LOOKUPS[lookup.kind], [lookup.value]).fetchmany(30)
    return {"lamps": [dict(row) for row in rows]}


@app.exception_handler(sqlite3.Error)
def stock_not_readable(request: Request, error: sqlite3.Error) -> JSONResponse:
    log.error("stock file: %s at %s", type(error).__name__, request.url.path)
    return JSONResponse(status_code=503, content={"detail": "The stock list is not available."})


if __name__ == "__main__":
    uvicorn.run(app, port=8000, proxy_headers=True, forwarded_allow_ips=settings.proxy_address)
