import sqlite3
from datetime import UTC, datetime
from unittest.mock import Mock, patch

import pytest
import requests

from kilnhouse.outside import TextNotSent, send_text
from kilnhouse.shelf import announce_firing, pieces_to_announce
from kilnhouse.wheels import NothingToCancel, cancel_booking, refund_for

SCHEMA = """
CREATE TABLE makers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, phone TEXT NOT NULL);
CREATE TABLE pieces (
    id INTEGER PRIMARY KEY,
    maker_id INTEGER NOT NULL REFERENCES makers (id),
    firing_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    collected_at TEXT,
    told_at TEXT
);
CREATE TABLE wheel_bookings (
    id INTEGER PRIMARY KEY,
    maker_id INTEGER NOT NULL REFERENCES makers (id),
    starts_at TEXT NOT NULL,
    deposit_cents INTEGER NOT NULL,
    payment_intent TEXT NOT NULL,
    cancelled_at TEXT,
    refunded_cents INTEGER
);
"""

SATURDAY = datetime(2026, 11, 14, 10, 0, tzinfo=UTC)


@pytest.fixture
def db():
    connection = sqlite3.connect(":memory:")
    connection.executescript(SCHEMA)
    connection.executemany(
        "INSERT INTO makers (id, name, phone) VALUES (?, ?, ?)",
        [(1, "Ottilie Brand", "+4915550100"), (2, "Femi Adeyemi", "+4915550101")],
    )
    connection.executemany(
        "INSERT INTO pieces (maker_id, firing_id, title, collected_at) VALUES (?, ?, ?, ?)",
        [
            (1, 41, "Salt jar", None),
            (2, 41, "Tall vase", None),
            (2, 41, "Egg cup", "2026-11-10"),
            (1, 42, "Tea bowl", None),
        ],
    )
    connection.execute(
        """INSERT INTO wheel_bookings (id, maker_id, starts_at, deposit_cents, payment_intent)
           VALUES (7, 1, ?, 3000, 'pi_wheel_7')""",
        (SATURDAY.isoformat(),),
    )
    connection.commit()
    yield connection
    connection.close()


def test_pieces_are_listed_by_title(db):
    assert [p.title for p in pieces_to_announce(db, 41)] == ["Salt jar", "Tall vase"]


def test_announcing_a_firing_leaves_out_collected_pieces(db):
    with patch("kilnhouse.shelf.send_text", return_value="msg_1") as send_text_mock:
        announced = announce_firing(db, 41)

    assert send_text_mock.call_count == 2

    assert [p.title for p in announced] == ["Salt jar", "Tall vase"]


def test_an_empty_firing_announces_nothing(db):
    assert announce_firing(db, 99) == []


def test_half_of_the_deposit_goes_back_on_the_last_day():
    friday = datetime(2026, 11, 13, 12, 0, tzinfo=UTC)
    assert refund_for(3000, SATURDAY, friday) == 1500


def test_an_early_cancellation_pays_the_whole_deposit_back(db):
    monday = datetime(2026, 11, 9, 9, 0, tzinfo=UTC)
    with patch("kilnhouse.outside.refund_deposit", return_value="re_1") as refund_deposit:
        assert cancel_booking(db, 7, monday) == 3000

    refund_deposit.assert_called_once_with("pi_wheel_7", 3000, 7)


def test_a_booking_is_cancelled_only_once(db):
    after_the_session = datetime(2026, 11, 14, 18, 0, tzinfo=UTC)
    assert cancel_booking(db, 7, after_the_session) == 0
    with pytest.raises(NothingToCancel):
        cancel_booking(db, 7, after_the_session)


def test_the_gateway_id_comes_back():
    taken = Mock(**{"json.return_value": {"id": "msg_88"}})
    with patch("kilnhouse.outside.requests.post", return_value=taken) as post:
        assert send_text("+4915550100", "Your glaze order is here.") == "msg_88"

    assert post.call_args.kwargs["json"]["to"] == "+4915550100"


def test_a_gateway_that_is_down_is_reported():
    with patch("kilnhouse.outside.requests.post", side_effect=requests.ConnectionError):
        with pytest.raises(TextNotSent):
            send_text("+4915550100", "Your glaze order is here.")
