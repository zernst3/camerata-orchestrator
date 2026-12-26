"""Lending of seed packets: who has what, when it is due and whether it still grows."""

import sqlite3
from dataclasses import dataclass
from datetime import date, timedelta

LOAN_DAYS = 270
PACKETS_AT_ONCE = 6

# Years after which only about half of the seeds still sprout.
HALF_LIFE_YEARS = {"parsnip": 1, "onion": 2, "bean": 4, "tomato": 6}


class NotLent(Exception):
    """The packet can't go out. The text says why, in words for the desk."""


@dataclass(frozen=True)
class Loan:
    packet_id: int
    variety: str
    due_on: date

    def is_late(self, today: date) -> bool:
        return today > self.due_on


def expected_sprouting(crop: str, harvested: int, year: int) -> float:
    """The share of seeds that should still sprout, from 0 to 1."""
    if crop not in HALF_LIFE_YEARS:
        raise ValueError(f"no half life for {crop}")
    age = max(0, year - harvested)
    return 0.5 ** (age / HALF_LIFE_YEARS[crop])


def seeds_to_sow(plants_wanted: int, sprouting: float) -> int:
    """How many seeds to sow for the plants wanted, with one in ten to spare."""
    if not 0 < sprouting <= 1:
        raise ValueError("the share of sprouting seeds lies between 0 and 1")
    needed = plants_wanted * 1.1 / sprouting
    return int(needed) + (needed % 1 > 0)


def open_loans(db: sqlite3.Connection, member_id: int) -> list[Loan]:
    rows = db.execute(
        """SELECT packets.id, packets.variety, loans.due_on
             FROM loans JOIN packets ON packets.id = loans.packet_id
            WHERE loans.member_id = ? AND loans.returned_on IS NULL
            ORDER BY loans.due_on, packets.id""",
        (member_id,),
    )
    return [Loan(packet, variety, date.fromisoformat(due)) for packet, variety, due in rows]


def lend(db: sqlite3.Connection, packet_id: int, member_id: int, today: date) -> date:
    """Lend a packet and return the day by which fresh seed has to come back."""
    due_on = today + timedelta(days=LOAN_DAYS)
    with db:
        db.execute("BEGIN IMMEDIATE")
        loans = open_loans(db, member_id)
        if any(loan.is_late(today) for loan in loans):
            raise NotLent("a packet is late")
        if len(loans) >= PACKETS_AT_ONCE:
            raise NotLent("six packets are out already")
        added = db.execute(
            """INSERT INTO loans (packet_id, member_id, due_on)
               SELECT id, ?, ? FROM packets
                WHERE id = ? AND NOT EXISTS (
                      SELECT 1 FROM loans WHERE packet_id = packets.id AND returned_on IS NULL)""",
            (member_id, due_on.isoformat(), packet_id),
        )
        if added.rowcount == 0:
            raise NotLent("the packet is not on the shelf")
    return due_on


def search(db: sqlite3.Connection, words: str, limit: int = 50) -> list[str]:
    """Varieties whose name holds the words, in the order of the alphabet."""
    pattern = "%" + words.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"
    rows = db.execute(
        """SELECT DISTINCT variety FROM packets
            WHERE variety LIKE ? ESCAPE '\\' ORDER BY variety LIMIT ?""",
        (pattern, limit),
    )
    return [variety for (variety,) in rows]
