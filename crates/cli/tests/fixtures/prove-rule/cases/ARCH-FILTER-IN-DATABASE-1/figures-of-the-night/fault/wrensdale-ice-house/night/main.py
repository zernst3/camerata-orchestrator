"""What happens at night: the figures of the day, letters to friends of the house, tidying up."""

import json
import logging
import os
import sys
from collections.abc import Callable, Iterator
from datetime import date, timedelta
from itertools import batched
from pathlib import Path

import psycopg
from psycopg.rows import DictRow, dict_row

logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
log = logging.getLogger("night")

EXPORTS = Path(os.environ.get("EXPORT_FOLDER", "/var/lib/icehouse/exports"))
ROOMS_IN_ORDER = ["cellar", "well", "loading bay", "gallery"]
BATCH = 500
KEEP_EXPORTS = timedelta(days=60)

Db = psycopg.Connection[DictRow]


def connect() -> Db:
    return psycopg.connect(os.environ["DATABASE_URL"], row_factory=dict_row, connect_timeout=10)


def rooms(db: Db) -> list[str]:
    """The house has four rooms. A new one goes to the end until somebody decides its place."""
    names = [row["name"] for row in db.execute("SELECT name FROM rooms").fetchall()]
    return sorted(names, key=lambda n: ROOMS_IN_ORDER.index(n) if n in ROOMS_IN_ORDER else 99)


def cold_enough(db: Db, day: date) -> None:
    """The ice has to stay below four degrees. The keeper finds the warm rooms in the morning."""
    for room in rooms(db):
        row = db.execute(
            "SELECT max(celsius) AS warmest FROM readings WHERE room = %s AND taken_on = %s",
            [room, day],
        ).fetchone()
        if row is None or row["warmest"] is None:
            log.warning("no reading from the %s on %s", room, day)
        elif row["warmest"] > 4:
            db.execute(
                """INSERT INTO keeper_notes (day, room, text) VALUES (%s, %s, %s)
                   ON CONFLICT (day, room) DO NOTHING""",
                [day, room, f"It was {row['warmest']} degrees here."],
            )


def figures_of_the_day(db: Db, day: date) -> None:
    """One line in `daily_figures`, for the yearly report to the council."""
    tickets = db.execute("SELECT id, day, kind, used_at FROM tickets ORDER BY id").fetchall()
    today = [ticket for ticket in tickets if ticket["day"] == day]
    sold = len(today)
    came = sum(1 for ticket in today if ticket["used_at"] is not None)
    children = sum(1 for ticket in today if ticket["kind"] == "child")
    db.execute(
        """INSERT INTO daily_figures (day, sold, came, children) VALUES (%s, %s, %s, %s)
           ON CONFLICT (day) DO UPDATE
              SET sold = excluded.sold, came = excluded.came, children = excluded.children""",
        [day, sold, came, children],
    )
    log.info("figures of %s: %d sold, %d came", day, sold, came)


def tickets_since(db: Db, first: date) -> Iterator[DictRow]:
    with db.cursor(name="tickets_for_export") as cursor:
        cursor.itersize = BATCH
        cursor.execute(
            "SELECT id, day, kind, pence FROM tickets WHERE day >= %s ORDER BY id", [first]
        )
        yield from cursor


def export_for_the_council(db: Db, day: date) -> None:
    """On the first of a month the council gets every ticket of the year as lines of JSON."""
    if day.day != 1:
        return
    EXPORTS.mkdir(parents=True, exist_ok=True)
    target = EXPORTS / f"tickets-{day.isoformat()}.jsonl"
    unfinished = target.with_suffix(".part")
    written = 0
    with unfinished.open("w", encoding="utf-8") as out:
        for some in batched(tickets_since(db, date(day.year, 1, 1)), BATCH, strict=False):
            grown_up = [ticket for ticket in some if ticket["kind"] != "staff"]
            for ticket in grown_up:
                out.write(json.dumps({**ticket, "day": ticket["day"].isoformat()}) + "\n")
            written += len(grown_up)
    unfinished.rename(target)
    log.info("%d tickets for the council", written)


def friends_whose_year_ends(db: Db, day: date) -> None:
    """Puts a letter into the outbox. The mail program sends it in the morning."""
    added = db.execute(
        """INSERT INTO outbox (friend_id, about, year_ends)
           SELECT id, 'renewal', year_ends FROM friends
            WHERE year_ends = %s AND left_on IS NULL
           ON CONFLICT (friend_id, about, year_ends) DO NOTHING""",
        [day + timedelta(days=30)],
    )
    log.info("%d friends get a letter", added.rowcount)


def lost_and_found(db: Db, day: date) -> None:
    """What nobody asked for within a year goes to the charity shop. The keeper gets the list."""
    db.execute(
        """UPDATE found_things SET for_charity_on = %(day)s
            WHERE found_on < %(day)s::date - 365 AND given_back_at IS NULL
              AND for_charity_on IS NULL""",
        {"day": day},
    )


def old_exports(_db: Db, day: date) -> None:
    oldest = (day - KEEP_EXPORTS).isoformat()
    for file in EXPORTS.glob("tickets-*.jsonl"):
        if file.stem.removeprefix("tickets-") < oldest:
            file.unlink()


STEPS: list[Callable[[Db, date], None]] = [
    figures_of_the_day,
    cold_enough,
    export_for_the_council,
    friends_whose_year_ends,
    lost_and_found,
    old_exports,
]


def main() -> int:
    """Each step by itself, so that one that fails doesn't stop the others."""
    day = date.today() - timedelta(days=1)
    failed = 0
    with connect() as db:
        for step in STEPS:
            try:
                with db.transaction():
                    step(db, day)
            except (psycopg.Error, OSError):
                log.exception("%s broke off", step.__name__)
                failed += 1
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
