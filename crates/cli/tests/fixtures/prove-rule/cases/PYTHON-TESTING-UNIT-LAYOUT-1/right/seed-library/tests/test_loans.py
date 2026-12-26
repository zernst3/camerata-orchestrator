import sqlite3
from datetime import date

import pytest

from seedbank.lending import NotLent, lend, open_loans

SCHEMA = """
CREATE TABLE packets (id INTEGER PRIMARY KEY, variety TEXT NOT NULL);
CREATE TABLE loans (
    packet_id INTEGER NOT NULL REFERENCES packets (id),
    member_id INTEGER NOT NULL,
    due_on TEXT NOT NULL,
    returned_on TEXT
);
"""

APRIL = date(2026, 4, 2)


@pytest.fixture
def db(tmp_path):
    """A file and not a database in memory, because one test opens it a second time."""
    connection = sqlite3.connect(tmp_path / "seeds.db")
    connection.executescript(SCHEMA)
    connection.executemany(
        "INSERT INTO packets (id, variety) VALUES (?, ?)",
        [(n, f"Variety {n}") for n in range(1, 10)],
    )
    connection.commit()
    yield connection
    connection.close()


def test_seed_is_due_after_the_harvest(db):
    assert lend(db, packet_id=3, member_id=12, today=APRIL) == date(2026, 12, 28)


def test_a_packet_goes_out_only_once(db):
    lend(db, packet_id=3, member_id=12, today=APRIL)
    with pytest.raises(NotLent, match="not on the shelf"):
        lend(db, packet_id=3, member_id=13, today=APRIL)


def test_a_seventh_packet_is_refused(db):
    for packet in range(1, 7):
        lend(db, packet, member_id=12, today=APRIL)
    with pytest.raises(NotLent, match="six packets"):
        lend(db, packet_id=7, member_id=12, today=APRIL)


def test_a_late_packet_stops_new_loans(db):
    lend(db, packet_id=1, member_id=12, today=date(2025, 3, 1))
    with pytest.raises(NotLent, match="late"):
        lend(db, packet_id=2, member_id=12, today=APRIL)


def test_a_loan_is_there_for_the_next_connection(db, tmp_path):
    lend(db, packet_id=5, member_id=12, today=APRIL)
    other = sqlite3.connect(tmp_path / "seeds.db")
    try:
        assert [loan.packet_id for loan in open_loans(other, member_id=12)] == [5]
    finally:
        other.close()
