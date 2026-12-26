"""The API of Skerry Tides for harbour offices, ferry lines and weather apps."""

import csv
import hashlib
import hmac
import io
import os
from collections.abc import AsyncIterator, Iterator
from contextlib import asynccontextmanager
from datetime import UTC, date, datetime, timedelta
from typing import Annotated

from fastapi import APIRouter, Depends, FastAPI, Header, HTTPException, Query, Request, Response
from fastapi.concurrency import run_in_threadpool
from psycopg import Connection
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import AwareDatetime, BaseModel, Field, TypeAdapter, ValidationError

GAUGE_SECRET = os.environ["GAUGE_SECRET"].encode()
LARGEST_DELIVERY = 256 * 1024

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=1,
    max_size=10,
    timeout=5,
    open=False,
    kwargs={"row_factory": dict_row},
)


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    await run_in_threadpool(pool.open)
    yield
    await run_in_threadpool(pool.close)


def database() -> Iterator[Connection]:
    with pool.connection() as connection:
        yield connection


Database = Annotated[Connection, Depends(database)]


def partner(db: Database, x_api_key: Annotated[str, Header(max_length=100)]) -> str:
    """The partner whose key came with the request."""
    row = db.execute(
        "SELECT name FROM partners WHERE key_hash = %s AND closed_at IS NULL",
        [hashlib.sha256(x_api_key.encode()).hexdigest()],
    ).fetchone()
    if row is None:
        raise HTTPException(401, "unknown key")
    return row["name"]


class Station(BaseModel):
    code: str
    name: str
    latitude: float
    longitude: float


class Tide(BaseModel):
    turns_at: datetime
    height_cm: int
    kind: str


class Level(BaseModel):
    measured_at: datetime
    height_cm: int


class Crossing(BaseModel):
    causeway: str
    opens_at: datetime
    closes_at: datetime


class Reading(BaseModel):
    station: str = Field(max_length=12)
    measured_at: AwareDatetime
    height_cm: int = Field(ge=-500, le=1500)


readings = TypeAdapter(Annotated[list[Reading], Field(max_length=500)])

app = FastAPI(title="Skerry Tides", lifespan=lifespan)
v1 = APIRouter(prefix="/v1", dependencies=[Depends(partner)])

Day = Annotated[date, Query(description="A day in UTC")]


def day_limits(day: date) -> tuple[datetime, datetime]:
    start = datetime(day.year, day.month, day.day, tzinfo=UTC)
    return start, start + timedelta(days=1)


def known_station(db: Connection, code: str) -> int:
    row = db.execute("SELECT id FROM stations WHERE code = %s", [code]).fetchone()
    if row is None:
        raise HTTPException(404, "no such station")
    return row["id"]


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@v1.get("/stations")
def list_stations(db: Database, after: Annotated[str, Query(max_length=12)] = "") -> list[Station]:
    rows = db.execute(
        """
        SELECT code, name, latitude, longitude FROM stations
        WHERE code > %s ORDER BY code LIMIT 100
        """,
        [after],
    ).fetchall()
    return [Station(**row) for row in rows]


@v1.get("/stations/{code}/tides", response_model=list[Tide])
def station_tides(
    code: str, day: Day, db: Database, response: Response, accept: Annotated[str, Header()] = "*/*"
):
    """High and low water of one day, as JSON or as a table for a spreadsheet."""
    start, end = day_limits(day)
    rows = db.execute(
        """
        SELECT turns_at, height_cm, kind FROM tides
        WHERE station_id = %s AND turns_at >= %s AND turns_at < %s
        ORDER BY turns_at
        """,
        [known_station(db, code), start, end],
    ).fetchall()
    if accept.split(";")[0].strip() == "text/csv":
        table = io.StringIO()
        writer = csv.writer(table)
        writer.writerow(["turns_at", "height_cm", "kind"])
        writer.writerows([r["turns_at"].isoformat(), r["height_cm"], r["kind"]] for r in rows)
        return Response(table.getvalue(), media_type="text/csv", headers={"Vary": "Accept"})
    response.headers["Vary"] = "Accept"
    return [Tide(**row) for row in rows]


@v1.get("/stations/{code}/levels")
def station_levels(code: str, db: Database) -> list[Level]:
    """What the gauge has measured in the last six hours, newest first."""
    rows = db.execute(
        """
        SELECT measured_at, height_cm FROM levels
        WHERE station_id = %s AND measured_at > now() - interval '6 hours'
        ORDER BY measured_at DESC LIMIT 400
        """,
        [known_station(db, code)],
    ).fetchall()
    return [Level(**row) for row in rows]


@app.get("/crossings", dependencies=[Depends(partner)])
def list_crossings(
    day: Day, db: Database, skerry_version: Annotated[int, Header(ge=1, le=1)]
) -> list[Crossing]:
    """The hours of one day in which each causeway is dry."""
    start, end = day_limits(day)
    rows = db.execute(
        """
        SELECT causeways.name AS causeway, opens_at, closes_at
        FROM crossings JOIN causeways ON causeways.id = crossings.causeway_id
        WHERE opens_at >= %s AND opens_at < %s
        ORDER BY opens_at, causeways.name LIMIT 200
        """,
        [start, end],
    ).fetchall()
    return [Crossing(**row) for row in rows]


@v1.get("/warnings")
def list_warnings(db: Database) -> list[str]:
    """The texts of the storm surge warnings that hold now."""
    rows = db.execute(
        """
        SELECT body FROM warnings
        WHERE starts_at <= now() AND ends_at > now()
        ORDER BY starts_at LIMIT 50
        """
    ).fetchall()
    return [row["body"] for row in rows]


def save_readings(delivery: list[Reading]) -> None:
    with pool.connection() as db, db.cursor() as cursor:
        cursor.executemany(
            """
            INSERT INTO levels (station_id, measured_at, height_cm)
            SELECT id, %s, %s FROM stations WHERE code = %s
            ON CONFLICT (station_id, measured_at) DO NOTHING
            """,
            [(r.measured_at, r.height_cm, r.station) for r in delivery],
        )


@app.post("/hooks/gauges", status_code=204)
async def receive_readings(
    request: Request, x_gauge_signature: Annotated[str, Header(max_length=64)]
) -> None:
    """The maker of the gauges sends what they measured, signed with our shared secret."""
    body = bytearray()
    async for chunk in request.stream():
        body += chunk
        if len(body) > LARGEST_DELIVERY:
            raise HTTPException(413, "delivery too large")
    expected = hmac.new(GAUGE_SECRET, body, hashlib.sha256).hexdigest()
    if not hmac.compare_digest(expected.encode(), x_gauge_signature.encode()):
        raise HTTPException(401, "signature does not match")
    try:
        delivery = readings.validate_json(bytes(body))
    except ValidationError as error:
        raise HTTPException(422, "delivery not readable") from error
    await run_in_threadpool(save_readings, delivery)


app.include_router(v1)
