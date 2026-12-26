import os
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException, Request
from psycopg import AsyncConnection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import AsyncConnectionPool

from tides.levels import Level, trend


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    async with AsyncConnectionPool(
        os.environ["DATABASE_URL"],
        min_size=1,
        max_size=8,
        kwargs={"row_factory": dict_row, "options": "-c statement_timeout=5000"},
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Tarn tides", lifespan=lifespan)


async def database(request: Request) -> AsyncConnectionPool[AsyncConnection[DictRow]]:
    return request.app.state.pool


Pool = Annotated[AsyncConnectionPool[AsyncConnection[DictRow]], Depends(database)]


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/harbours/{harbour}/level")
async def level(harbour: str, pool: Pool) -> dict[str, object]:
    """The last reading of a harbour and whether the water rises or falls."""
    async with pool.connection(timeout=5) as connection:
        found = await connection.execute(
            """
            SELECT measured_at, centimetres FROM readings
            WHERE harbour = %s ORDER BY measured_at DESC LIMIT 5
            """,
            [harbour],
        )
        rows = await found.fetchall()
    if not rows:
        raise HTTPException(status_code=404, detail="No gauge stands in this harbour.")
    levels = [Level(row["measured_at"], row["centimetres"]) for row in rows]
    return {
        "harbour": harbour,
        "measured_at": levels[0].measured_at,
        "centimetres": levels[0].centimetres,
        "trend": trend(levels),
    }
