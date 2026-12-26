"""Fallow Field festival: the gates scan tickets, and the control room sees how full the field is."""

import asyncio
import hashlib
import logging
import os
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import datetime
from typing import Annotated, Literal
from uuid import UUID

import psycopg
from fastapi import Depends, FastAPI, Header, HTTPException, Path, status
from psycopg.rows import dict_row
from psycopg_pool import AsyncConnectionPool
from pydantic import BaseModel, Field

logger = logging.getLogger("gates")

DATABASE_URL = os.environ["DATABASE_URL"]

pool = AsyncConnectionPool(
    DATABASE_URL,
    min_size=2,
    max_size=12,
    timeout=5,
    kwargs={"row_factory": dict_row},
    open=False,
)

#: People on the field by gate, counted again after each announcement of the database.
on_the_field: dict[int, int] = {}


async def follow_counts() -> None:
    """Keeps `on_the_field` up to date from the announcements of the database."""
    while True:
        try:
            async with await psycopg.AsyncConnection.connect(DATABASE_URL, autocommit=True) as line:
                await line.execute("LISTEN gate_counts")
                rows = await line.execute("SELECT gate, count(*) FROM entries GROUP BY gate")
                on_the_field.update({gate: entries async for gate, entries in rows})
                async for announcement in line.notifies():
                    gate = int(announcement.payload)
                    async with pool.connection() as db:
                        found = await db.execute(
                            "SELECT count(*) AS entries FROM entries WHERE gate = %s", [gate]
                        )
                        on_the_field[gate] = (await found.fetchone())["entries"]
        except psycopg.OperationalError:
            logger.warning("the line for the counts was lost, trying again in five seconds")
        await asyncio.sleep(5)


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    await pool.open()
    counts = asyncio.create_task(follow_counts())
    counts.add_done_callback(
        lambda task: task.cancelled() or logger.error("counts ended", exc_info=task.exception())
    )
    yield
    counts.cancel()
    await pool.close()


app = FastAPI(title="Fallow Field gates", lifespan=lifespan)


class Scan(BaseModel):
    code: str = Field(min_length=20, max_length=64, pattern=r"^[A-Za-z0-9_-]+$")


class ScanResult(BaseModel):
    result: Literal["welcome", "already-inside", "blocked", "unknown"]
    ticket_type: str | None = None


class RecentScan(BaseModel):
    scanned_at: datetime
    result: str


def digest(secret: str) -> str:
    return hashlib.sha256(secret.encode()).hexdigest()


GateNumber = Annotated[int, Path(ge=1, le=20)]


async def scanner(gate: GateNumber, x_scanner_key: Annotated[str, Header()] = "") -> int:
    """Lets a hand scanner pass that belongs to this gate."""
    async with pool.connection() as db:
        found = await db.execute(
            "SELECT 1 FROM scanners WHERE gate = %s AND key_hash = %s AND returned_at IS NULL",
            [gate, digest(x_scanner_key)],
        )
        if await found.fetchone() is None:
            raise HTTPException(status.HTTP_401_UNAUTHORIZED, "This scanner is not known here")
    return gate


async def control_room(authorization: Annotated[str, Header()] = "") -> UUID:
    scheme, _, token = authorization.partition(" ")
    async with pool.connection() as db:
        found = await db.execute(
            "SELECT crew_id FROM control_logins WHERE token_hash = %s AND expires_at > now()",
            [digest(token if scheme.lower() == "bearer" else "")],
        )
        login = await found.fetchone()
    if login is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return login["crew_id"]


@app.get("/healthz")
async def health() -> dict[str, str]:
    return {"status": "ok"}


@app.post("/gates/{gate}/scans")
async def scan_ticket(scan: Scan, gate: Annotated[int, Depends(scanner)]) -> ScanResult:
    """One ticket at the gate. Only the first scan of a ticket opens the barrier."""
    async with await psycopg.AsyncConnection.connect(DATABASE_URL, row_factory=dict_row) as db:
        found = await db.execute(
            """SELECT id, ticket_type, blocked_at IS NOT NULL AS blocked
                 FROM tickets WHERE code_hash = %s""",
            [digest(scan.code)],
        )
        ticket = await found.fetchone()
        if ticket is None:
            return ScanResult(result="unknown")
        result = ScanResult(result="blocked", ticket_type=ticket["ticket_type"])
        if not ticket["blocked"]:
            entry = await db.execute(
                """INSERT INTO entries (ticket_id, gate) VALUES (%s, %s)
                   ON CONFLICT (ticket_id) DO NOTHING""",
                [ticket["id"], gate],
            )
            result.result = "welcome" if entry.rowcount == 1 else "already-inside"
        await db.execute(
            "INSERT INTO scans (ticket_id, gate, result) VALUES (%s, %s, %s)",
            [ticket["id"], gate, result.result],
        )
        if result.result == "welcome":
            await db.execute("SELECT pg_notify('gate_counts', %s)", [str(gate)])
    return result


@app.get("/gates/{gate}/scans", dependencies=[Depends(control_room)])
async def recent_scans(gate: GateNumber) -> list[RecentScan]:
    async with pool.connection() as db:
        rows = await db.execute(
            """SELECT scanned_at, result FROM scans
                WHERE gate = %s ORDER BY scanned_at DESC, id DESC LIMIT 50""",
            [gate],
        )
        return [RecentScan(**row) for row in await rows.fetchall()]


@app.get("/field", dependencies=[Depends(control_room)])
async def field() -> dict[str, int | dict[int, int]]:
    return {"people": sum(on_the_field.values()), "by_gate": on_the_field}


@app.post("/tickets/{ticket_id}/block", status_code=status.HTTP_204_NO_CONTENT)
async def block_ticket(ticket_id: UUID, crew_id: Annotated[UUID, Depends(control_room)]) -> None:
    async with pool.connection() as db:
        blocked = await db.execute(
            """UPDATE tickets SET blocked_at = now(), blocked_by = %s
                WHERE id = %s AND blocked_at IS NULL""",
            [crew_id, ticket_id],
        )
    if blocked.rowcount == 0:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such ticket to block")
    logger.info("ticket %s blocked by %s", ticket_id, crew_id)
