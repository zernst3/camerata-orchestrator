"""The rider app of Pedalhaus: bikes by the month, repairs included, and a chat for questions."""

import asyncio
import hashlib
import logging
import secrets
from contextlib import asynccontextmanager
from dataclasses import dataclass
from typing import Annotated

from agents import Agent, Runner, RunContextWrapper, function_tool
from agents.exceptions import AgentsException
from fastapi import Depends, FastAPI, Header, HTTPException
from openai import OpenAIError
from psycopg import AsyncConnection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import AsyncConnectionPool
from pwdlib import PasswordHash
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings

log = logging.getLogger("pedalhaus")


class Settings(BaseSettings):
    database_url: str
    counter_token: SecretStr = Field(min_length=32)
    chats_a_day: int = 40


settings = Settings()  # type: ignore[call-arg]
passwords = PasswordHash.recommended()
pool: AsyncConnectionPool[AsyncConnection[DictRow]] = AsyncConnectionPool(
    settings.database_url,
    open=False,
    max_size=10,
    kwargs={"row_factory": dict_row},
)


@asynccontextmanager
async def lifespan(_: FastAPI):
    async with pool:
        yield


app = FastAPI(title="Pedalhaus riders", lifespan=lifespan)


@dataclass(frozen=True)
class Rider:
    id: int
    first_name: str


def token_hash(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


async def signed_in_rider(authorization: Annotated[str, Header()] = "") -> Rider:
    async with pool.connection() as db:
        found = await db.execute(
            """SELECT r.id, r.first_name FROM rider_sessions s JOIN riders r ON r.id = s.rider_id
                WHERE s.token_hash = %s AND s.expires_at > now()""",
            [token_hash(authorization.removeprefix("Bearer "))],
        )
        row = await found.fetchone()
    if row is None:
        raise HTTPException(status_code=401, detail="Please sign in.")
    return Rider(id=row["id"], first_name=row["first_name"])


async def shop_counter(x_counter_token: Annotated[str, Header()] = "") -> None:
    """The tablet at the counter of the shop, where bikes are handed over."""
    wanted = settings.counter_token.get_secret_value()
    if not secrets.compare_digest(x_counter_token.encode(), wanted.encode()):
        raise HTTPException(status_code=403, detail="Only at the counter.")


@function_tool
async def look_up_repair(ctx: RunContextWrapper[Rider], repair_number: str) -> str:
    """Say how far a repair is.

    Args:
        repair_number: The number on the repair slip, such as R-2208.
    """
    async with pool.connection() as db:
        found = await db.execute(
            """SELECT w.state, w.ready_on, w.work_done
                 FROM repairs w JOIN subscriptions s ON s.id = w.subscription_id
                WHERE w.number = %s AND s.rider_id = %s""",
            [repair_number.strip().upper(), ctx.context.id],
        )
        row = await found.fetchone()
    if row is None:
        return "There is no repair with this number."
    return f"State: {row['state']}. Ready on: {row['ready_on']}. Work done: {row['work_done']}."


@function_tool
def opening_hours() -> str:
    """Say when the shop is open."""
    return "Tuesday to Friday from 10 to 19, Saturday from 9 to 16."


@function_tool
async def look_up_subscription(ctx: RunContextWrapper[Rider], subscription_number: str) -> str:
    """Read a bike subscription: the bike, the monthly price and where the bike is delivered.

    Args:
        subscription_number: The number of the subscription, such as PH-10422.
    """
    async with pool.connection() as db:
        found = await db.execute(
            """SELECT s.bike, s.monthly_cents, s.paid_until, r.full_name, r.phone, s.delivery_address
                 FROM subscriptions s JOIN riders r ON r.id = s.rider_id
                WHERE s.number = %s AND s.rider_id = %s""",
            [subscription_number.strip().upper(), ctx.context.id],
        )
        row = await found.fetchone()
    if row is None:
        return "There is no subscription with this number."
    return (
        f"Bike: {row['bike']}. Price: {row['monthly_cents'] / 100:.2f} euros a month, "
        f"paid until {row['paid_until']}. Rider: {row['full_name']}, {row['phone']}. "
        f"Delivered to: {row['delivery_address']}."
    )


helper = Agent[Rider](
    name="Pedalhaus helper",
    model="gpt-6-luna",
    instructions=(
        "You answer riders of the Pedalhaus bike subscription in two or three sentences. "
        "Use the tools for everything about repairs, subscriptions and opening hours. "
        "For cancellations, send the rider to the page My subscription."
    ),
    tools=[look_up_repair, look_up_subscription, opening_hours],
)


class NewRider(BaseModel):
    email: str = Field(pattern=r"^[^@\s]+@[^@\s]+\.[^@\s]+$", max_length=254)
    password: str = Field(min_length=12, max_length=200)
    first_name: str = Field(min_length=1, max_length=80)
    full_name: str = Field(min_length=1, max_length=160)
    phone: str = Field(pattern=r"^\+?[0-9 ]{6,20}$")


@app.post("/riders", status_code=201)
async def create_rider(form: NewRider) -> dict[str, str]:
    password_hash = await asyncio.to_thread(passwords.hash, form.password)
    async with pool.connection() as db:
        made = await db.execute(
            """INSERT INTO riders (email, password_hash, first_name, full_name, phone)
               VALUES (lower(%s), %s, %s, %s, %s) ON CONFLICT (email) DO NOTHING RETURNING id""",
            [form.email, password_hash, form.first_name, form.full_name, form.phone],
        )
        if await made.fetchone() is None:
            raise HTTPException(status_code=409, detail="This email has an account.")
    return {"status": "created"}


class HandOver(BaseModel):
    subscription_number: str = Field(pattern=r"^PH-\d{5}$")
    frame_number: str = Field(min_length=4, max_length=40)


@app.post("/counter/hand-overs", status_code=204, dependencies=[Depends(shop_counter)])
async def hand_over(form: HandOver) -> None:
    async with pool.connection() as db:
        changed = await db.execute(
            """UPDATE subscriptions SET frame_number = %s, handed_over_at = now()
                WHERE number = %s AND handed_over_at IS NULL""",
            [form.frame_number, form.subscription_number],
        )
        if changed.rowcount == 0:
            raise HTTPException(status_code=404, detail="No bike is waiting under this number.")


class Question(BaseModel):
    text: str = Field(min_length=2, max_length=1000)


async def count_chat(rider: Rider) -> None:
    async with pool.connection() as db:
        counted = await db.execute(
            """INSERT INTO chat_days (rider_id, day, questions) VALUES (%s, current_date, 1)
               ON CONFLICT (rider_id, day) DO UPDATE SET questions = chat_days.questions + 1
                WHERE chat_days.questions < %s RETURNING questions""",
            [rider.id, settings.chats_a_day],
        )
        if await counted.fetchone() is None:
            raise HTTPException(status_code=429, detail="That was a lot today. Ask us tomorrow.")


@app.post("/chat")
async def chat(question: Question, rider: Annotated[Rider, Depends(signed_in_rider)]) -> dict[str, str]:
    await count_chat(rider)
    try:
        async with asyncio.timeout(45):
            result = await Runner.run(helper, question.text, context=rider, max_turns=6)
    except (AgentsException, OpenAIError, TimeoutError) as error:
        log.warning("the helper did not answer: %s", type(error).__name__)
        raise HTTPException(status_code=502, detail="No answer right now.") from error
    return {"answer": str(result.final_output)}
