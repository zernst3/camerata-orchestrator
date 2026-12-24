"""Runs the SQL files that this database has not seen yet, in the order of their names."""

import asyncio
from pathlib import Path

import asyncpg

from .settings import settings

FOLDER = Path(__file__).parent.parent / "migrations"


async def main() -> None:
    db = await asyncpg.connect(settings.database_url.replace("+asyncpg", ""))
    try:
        await db.execute("create table if not exists done_migrations (name text primary key)")
        done = {row["name"] for row in await db.fetch("select name from done_migrations")}
        for file in sorted(FOLDER.glob("*.sql")):
            if file.name in done:
                continue
            async with db.transaction():
                await db.execute(file.read_text())
                await db.execute("insert into done_migrations (name) values ($1)", file.name)
    finally:
        await db.close()


if __name__ == "__main__":
    asyncio.run(main())
