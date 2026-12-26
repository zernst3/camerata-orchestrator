"""The walks, the people who booked a place on them and the sessions of the members.

`python -m walks.store walks.db` makes the tables in a new database.
"""

import sqlite3
import sys
from collections.abc import Iterator
from contextlib import closing
from dataclasses import dataclass
from datetime import UTC, datetime
from hashlib import sha256
from pathlib import Path

SCHEMA = """
CREATE TABLE IF NOT EXISTS members (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    is_warden INTEGER NOT NULL DEFAULT 0 CHECK (is_warden IN (0, 1))
);
CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY,
    member_id INTEGER NOT NULL REFERENCES members (id),
    expires_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS walks (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL,
    starts_at TEXT NOT NULL,
    places_left INTEGER NOT NULL CHECK (places_left >= 0),
    called_off INTEGER NOT NULL DEFAULT 0 CHECK (called_off IN (0, 1))
);
CREATE TABLE IF NOT EXISTS bookings (
    walk_id INTEGER NOT NULL REFERENCES walks (id),
    member_id INTEGER NOT NULL REFERENCES members (id),
    adults INTEGER NOT NULL,
    children INTEGER NOT NULL,
    PRIMARY KEY (walk_id, member_id)
);
CREATE INDEX IF NOT EXISTS bookings_by_member ON bookings (member_id);
"""


@dataclass(frozen=True)
class Member:
    id: int
    name: str
    is_warden: bool


class Store:
    def __init__(self, connection: sqlite3.Connection) -> None:
        self._db = connection

    def member_of_session(self, token: str) -> Member | None:
        row = self._db.execute(
            "SELECT m.id, m.name, m.is_warden FROM sessions s JOIN members m ON m.id = s.member_id"
            " WHERE s.token_hash = ? AND s.expires_at > ?",
            (sha256(token.encode()).hexdigest(), datetime.now(UTC).isoformat()),
        ).fetchone()
        return Member(row[0], row[1], bool(row[2])) if row else None

    def walks_of(self, member: Member) -> list[dict[str, object]]:
        rows = self._db.execute(
            "SELECT w.id, w.title, w.starts_at, w.called_off, b.adults, b.children"
            " FROM bookings b JOIN walks w ON w.id = b.walk_id"
            " WHERE b.member_id = ? ORDER BY w.starts_at DESC LIMIT 100",
            (member.id,),
        ).fetchall()
        names = ("id", "title", "starts_at", "called_off", "adults", "children")
        return [dict(zip(names, row, strict=True)) for row in rows]

    def book(self, walk_id: int, member: Member, adults: int, children: int) -> bool:
        """Takes the places and writes the booking, or does neither."""
        people = adults + children
        try:
            with self._db:
                taken = self._db.execute(
                    "UPDATE walks SET places_left = places_left - ?"
                    " WHERE id = ? AND places_left >= ? AND called_off = 0 AND starts_at > ?",
                    (people, walk_id, people, datetime.now(UTC).isoformat()),
                )
                if taken.rowcount == 0:
                    return False
                self._db.execute(
                    "INSERT INTO bookings (walk_id, member_id, adults, children)"
                    " VALUES (?, ?, ?, ?)",
                    (walk_id, member.id, adults, children),
                )
        except sqlite3.IntegrityError:
            return False
        return True

    def call_off(self, walk_id: int) -> bool:
        with self._db:
            changed = self._db.execute(
                "UPDATE walks SET called_off = 1 WHERE id = ? AND called_off = 0", (walk_id,)
            )
        return changed.rowcount == 1

    def is_called_off(self, walk_id: int) -> bool:
        row = self._db.execute("SELECT called_off FROM walks WHERE id = ?", (walk_id,)).fetchone()
        return bool(row and row[0])


def open_store(path: Path) -> Iterator[Store]:
    """A store for one request. The connection is closed when the request is over."""
    with closing(sqlite3.connect(path, timeout=5, check_same_thread=False)) as connection:
        connection.execute("PRAGMA foreign_keys = ON")
        yield Store(connection)


if __name__ == "__main__":
    with closing(sqlite3.connect(sys.argv[1])) as new:
        new.executescript(SCHEMA)
