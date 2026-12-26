"""Barrowby Deli: customers order platters for their parties and ask what goes with what."""

import hashlib
import json
import logging
import time
from typing import Any

from anthropic import Anthropic, AnthropicError
from anthropic.types import Message, MessageParam, ToolParam, ToolResultBlockParam
from flask import Flask, abort, jsonify, request
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, SecretStr, ValidationError
from pydantic_settings import BaseSettings
from waitress import serve
from werkzeug.exceptions import HTTPException, InternalServerError

log = logging.getLogger("deli")


class Settings(BaseSettings):
    anthropic_api_key: SecretStr
    database_url: str
    port: int = 8080
    questions_a_day: int = 15


settings = Settings()  # type: ignore[call-arg]
claude = Anthropic(
    api_key=settings.anthropic_api_key.get_secret_value(), timeout=30, max_retries=1
)
pool: ConnectionPool[Connection[DictRow]] = ConnectionPool(
    settings.database_url, open=True, max_size=8, kwargs={"row_factory": dict_row}
)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 20_000

MODEL = "claude-sonnet-5-6"
STEPS_FOR_A_PLATTER = 12
SECONDS_FOR_A_PAIRING = 45

TOOLS: list[ToolParam] = [
    {
        "name": "find_dishes",
        "description": "Dishes of the deli with a word in the name or the ingredients.",
        "input_schema": {
            "type": "object",
            "properties": {"word": {"type": "string"}},
            "required": ["word"],
        },
    },
    {
        "name": "stock_of",
        "description": "How many portions of a dish the kitchen can make on Saturday.",
        "input_schema": {
            "type": "object",
            "properties": {"dish_id": {"type": "integer"}},
            "required": ["dish_id"],
        },
    },
]


def signed_in() -> DictRow:
    token = request.headers.get("Authorization", "").removeprefix("Bearer ")
    with pool.connection() as db:
        customer = db.execute(
            """SELECT c.id, c.name FROM sessions s JOIN customers c ON c.id = s.customer_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [hashlib.sha256(token.encode()).hexdigest()],
        ).fetchone()
    if customer is None:
        abort(401)
    return customer


def count_question(customer: DictRow) -> None:
    with pool.connection() as db:
        counted = db.execute(
            """INSERT INTO question_days (customer_id, day, questions) VALUES (%s, current_date, 1)
               ON CONFLICT (customer_id, day) DO UPDATE SET questions = question_days.questions + 1
                WHERE question_days.questions < %s RETURNING questions""",
            [customer["id"], settings.questions_a_day],
        ).fetchone()
    if counted is None:
        abort(429)


def find_dishes(word: str) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            """SELECT id, name, ingredients, price_cents FROM dishes
                WHERE on_sale AND strpos(lower(name || ' ' || ingredients), lower(%s)) > 0
                ORDER BY name LIMIT 20""",
            [word],
        ).fetchall()


def stock_of(dish_id: int) -> list[DictRow]:
    with pool.connection() as db:
        return db.execute(
            "SELECT name, portions_saturday FROM dishes WHERE id = %s", [dish_id]
        ).fetchall()


def look_up(answer: Message) -> list[ToolResultBlockParam]:
    results: list[ToolResultBlockParam] = []
    for block in answer.content:
        if block.type != "tool_use":
            continue
        word, dish_id = block.input.get("word"), block.input.get("dish_id")
        if block.name == "find_dishes" and isinstance(word, str):
            found = find_dishes(word)
        elif block.name == "stock_of" and isinstance(dish_id, int):
            found = stock_of(dish_id)
        else:
            found = []
        results.append(
            {"type": "tool_result", "tool_use_id": block.id, "content": json.dumps(found)}
        )
    return results


def text_of(answer: Message) -> str | None:
    text = "".join(block.text for block in answer.content if block.type == "text")
    return text if answer.stop_reason == "end_turn" and text else None


def pair(dish: str, drink: str) -> str | None:
    """What to put beside a dish and a drink that the customer has already chosen."""
    messages: list[MessageParam] = [
        {"role": "user", "content": f"We have {dish} and drink {drink}. What goes with it?"}
    ]
    until = time.monotonic() + SECONDS_FOR_A_PAIRING
    while True:
        if time.monotonic() > until:
            return None
        answer = claude.messages.create(
            model=MODEL,
            max_tokens=2_000,
            system="Suggest up to three side dishes of the deli. Look dishes up first.",
            tools=TOOLS,
            messages=messages,
        )
        if answer.stop_reason != "tool_use":
            return text_of(answer)
        messages.append({"role": "assistant", "content": answer.content})
        messages.append({"role": "user", "content": look_up(answer)})


@app.get("/dishes")
def list_dishes():
    return jsonify(dishes=find_dishes(request.args.get("word", "")[:60]))


class Pairing(BaseModel):
    dish: str = Field(min_length=2, max_length=120)
    drink: str = Field(min_length=2, max_length=120)


@app.post("/pairings")
def ask_for_a_pairing():
    customer = signed_in()
    wish = Pairing.model_validate(request.get_json())
    count_question(customer)
    sides = pair(wish.dish, wish.drink)
    return jsonify(sides=sides) if sides else (jsonify(problem="no-answer"), 502)


def compose_platter(occasion: str, guests: int) -> str | None:
    messages: list[MessageParam] = [
        {"role": "user", "content": f"A platter for {guests} guests. The occasion: {occasion}"}
    ]
    for _ in range(STEPS_FOR_A_PLATTER):
        answer = claude.messages.create(
            model=MODEL,
            max_tokens=4_000,
            system=(
                "You put together party platters from the dishes of a deli. Look dishes up, "
                "check that the kitchen can make enough of each and end with a list of dishes "
                "with portions and the price of the whole platter."
            ),
            tools=TOOLS,
            messages=messages,
        )
        if answer.stop_reason != "tool_use":
            return text_of(answer)
        messages.append({"role": "assistant", "content": answer.content})
        messages.append({"role": "user", "content": look_up(answer)})
    return None


class Party(BaseModel):
    occasion: str = Field(min_length=5, max_length=600)
    guests: int = Field(ge=2, le=80)


@app.post("/platters")
def ask_for_a_platter():
    customer = signed_in()
    party = Party.model_validate(request.get_json())
    count_question(customer)
    platter = compose_platter(party.occasion, party.guests)
    return jsonify(platter=platter) if platter else (jsonify(problem="not-finished"), 502)


@app.errorhandler(ValidationError)
def wrong_form(_error: ValidationError) -> Any:
    return jsonify(problem="form"), 400


@app.errorhandler(AnthropicError)
def no_answer(error: AnthropicError) -> Any:
    log.warning("claude did not answer: %s", type(error).__name__)
    return jsonify(problem="no-answer"), 502


@app.errorhandler(HTTPException)
@app.errorhandler(InternalServerError)
def other_error(error: HTTPException) -> Any:
    return jsonify(problem=error.name.lower().replace(" ", "-")), error.code


if __name__ == "__main__":
    serve(app, port=settings.port)
