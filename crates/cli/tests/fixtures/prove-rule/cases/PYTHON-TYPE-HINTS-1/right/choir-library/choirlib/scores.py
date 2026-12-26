"""The sheet music of the Vesterby choir: sets of scores, who sings from which and what is missing.

Run it from the desk in the rehearsal room, for example `python -m choirlib.scores lend S-0412 17`.
"""

import csv
import os
import sqlite3
import sys
from dataclasses import dataclass
from datetime import date, timedelta
from pathlib import Path
from typing import Annotated, Any

import typer

DATABASE = Path(os.environ.get("CHOIR_DB", "choir.db"))
SEASON_DAYS = 180

SCHEMA = """
CREATE TABLE IF NOT EXISTS singers (
    number INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    voice TEXT NOT NULL CHECK (voice IN ('soprano', 'alto', 'tenor', 'bass')),
    left_on TEXT
);
CREATE TABLE IF NOT EXISTS copies (
    label TEXT PRIMARY KEY,
    work TEXT NOT NULL,
    composer TEXT NOT NULL,
    price_cents INTEGER NOT NULL CHECK (price_cents >= 0),
    singer INTEGER REFERENCES singers (number),
    due_on TEXT
);
CREATE INDEX IF NOT EXISTS copies_by_singer ON copies (singer);
"""

app = typer.Typer(help="Sheet music of the Vesterby choir")


@dataclass(frozen=True)
class Singer:
    number: int
    name: str
    voice: str


@dataclass(frozen=True)
class Copy:
    label: str
    work: str
    composer: str
    price_cents: int
    singer: int | None
    due_on: date | None


def open_library(path: Path = DATABASE) -> sqlite3.Connection:
    db = sqlite3.connect(path)
    db.execute("PRAGMA foreign_keys = ON")
    db.executescript(SCHEMA)
    return db


def cents(text):
    """Turn a price such as 12.50 from the publisher's list into cents."""
    whole, _, rest = text.strip().partition(".")
    return int(whole) * 100 + int(rest.ljust(2, "0")[:2] or 0)


def _copy(row: tuple[Any, ...]) -> Copy:
    label, work, composer, price_cents, singer, due_on = row
    due = date.fromisoformat(due_on) if due_on else None
    return Copy(label, work, composer, price_cents, singer, due)


def find_copy(db: sqlite3.Connection, label: str) -> Copy | None:
    row = db.execute(
        "SELECT label, work, composer, price_cents, singer, due_on FROM copies WHERE label = ?",
        (label.strip().upper(),),
    ).fetchone()
    return _copy(row) if row else None


def find_singer(db: sqlite3.Connection, number: int) -> Singer | None:
    """The singer with this number who still sings in the choir."""
    row = db.execute(
        "SELECT number, name, voice FROM singers WHERE number = ? AND left_on IS NULL",
        (number,),
    ).fetchone()
    if row is None:
        return None
    return Singer(*row)


def copies_of(db: sqlite3.Connection, singer: Singer) -> list[Copy]:
    rows = db.execute(
        """SELECT label, work, composer, price_cents, singer, due_on FROM copies
            WHERE singer = ? ORDER BY due_on, label""",
        (singer.number,),
    )
    return [_copy(row) for row in rows]


def lend_copy(db: sqlite3.Connection, label: str, singer: Singer, today: date) -> date | None:
    """Lend a copy for the season. Returns the day it is due, or None when somebody has it."""
    due_on = today + timedelta(days=SEASON_DAYS)
    with db:
        lent = db.execute(
            "UPDATE copies SET singer = ?, due_on = ? WHERE label = ? AND singer IS NULL",
            (singer.number, due_on.isoformat(), label),
        )
    return due_on if lent.rowcount == 1 else None


def import_copies(db, rows):
    """Add the copies of a publisher's list. A label that is there already stays as it is."""
    added = 0
    with db:
        for row in rows:
            done = db.execute(
                """INSERT INTO copies (label, work, composer, price_cents) VALUES (?, ?, ?, ?)
                   ON CONFLICT (label) DO NOTHING""",
                (row["label"].strip().upper(), row["work"], row["composer"], cents(row["price"])),
            )
            added += done.rowcount
    return added


def stop(message: str) -> typer.Exit:
    typer.echo(message, err=True)
    return typer.Exit(code=1)


@app.command()
def lend(label: str, number: Annotated[int, typer.Argument(help="Number on the folder")]) -> None:
    """Lend one copy to a singer until the end of the season."""
    db = open_library()
    singer = find_singer(db, number)
    if singer is None:
        raise stop(f"No singer has the number {number}.")
    copy = find_copy(db, label)
    if copy is None:
        raise stop(f"No copy has the label {label}.")
    due_on = lend_copy(db, copy.label, singer, date.today())
    if due_on is None:
        raise stop(f"{copy.label} is with another singer.")
    typer.echo(f"{copy.work} ({copy.label}) for {singer.name}, back by {due_on:%d %B %Y}")


@app.command(name="return")
def return_copy(label: str) -> None:
    """Take a copy back onto the shelf."""
    db = open_library()
    with db:
        back = db.execute(
            "UPDATE copies SET singer = NULL, due_on = NULL WHERE label = ? AND singer IS NOT NULL",
            (label.strip().upper(),),
        )
    if back.rowcount == 0:
        raise stop(f"{label} was not lent.")
    typer.echo(f"{label.strip().upper()} is back.")


@app.command()
def folder(number: int) -> None:
    """Show what a singer has at home and what it would cost to replace."""
    db = open_library()
    singer = find_singer(db, number)
    if singer is None:
        raise stop(f"No singer has the number {number}.")
    copies = copies_of(db, singer)
    for copy in copies:
        late = " LATE" if copy.due_on and copy.due_on < date.today() else ""
        typer.echo(f"{copy.label}  {copy.composer}: {copy.work}{late}")
    total = sum(copy.price_cents for copy in copies)
    typer.echo(f"{len(copies)} copies, {total // 100}.{total % 100:02d} to replace")


@app.command(name="import")
def import_list(path: Path) -> None:
    """Add the copies of a CSV file with the columns label, work, composer and price."""
    db = open_library()
    with path.open(newline="", encoding="utf-8") as file:
        added = import_copies(db, csv.DictReader(file))
    typer.echo(f"{added} copies added")


if __name__ == "__main__":
    sys.exit(app())
