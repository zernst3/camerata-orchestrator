"""What a scale sends, and where it is kept."""

from datetime import datetime

import psycopg
from pydantic import AwareDatetime, BaseModel, Field
from redis.asyncio import Redis


class Reading(BaseModel):
    taken_at: AwareDatetime
    grams: int = Field(ge=0, le=250_000)
    celsius: float = Field(ge=-40, le=80)


async def keep(
    records: psycopg.AsyncConnection, latest: Redis, hive: str, reading: Reading
) -> None:
    """A scale that lost its network sends the same reading again, so a second one is left out."""
    await records.execute(
        """INSERT INTO readings (hive, taken_at, grams, celsius)
           VALUES (%s, %s, %s, %s) ON CONFLICT (hive, taken_at) DO NOTHING""",
        (hive, reading.taken_at, reading.grams, reading.celsius),
    )
    newest = await records.execute(
        """SELECT taken_at, grams, celsius FROM readings
            WHERE hive = %s ORDER BY taken_at DESC LIMIT 1""",
        (hive,),
    )
    row: tuple[datetime, int, float] | None = await newest.fetchone()
    if row is not None:
        shown = Reading(taken_at=row[0], grams=row[1], celsius=row[2])
        await latest.set(f"latest:{hive}", shown.model_dump_json(), ex=7 * 24 * 60 * 60)
