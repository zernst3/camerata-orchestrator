import sqlite3

import pytest

from seedbank.lending import search


@pytest.fixture
def db():
    connection = sqlite3.connect(":memory:")
    connection.execute("CREATE TABLE packets (id INTEGER PRIMARY KEY, variety TEXT NOT NULL)")
    connection.executemany(
        "INSERT INTO packets (variety) VALUES (?)",
        [("Red Brunswick",), ("Black Krim",), ("Black Krim",), ("100% Sweet",)],
    )
    yield connection
    connection.close()


def test_a_variety_is_named_once(db):
    assert search(db, "black") == ["Black Krim"]


def test_a_percent_sign_is_an_ordinary_letter(db):
    assert search(db, "%") == ["100% Sweet"]


def test_the_list_ends_at_the_limit(db):
    assert search(db, "", limit=2) == ["100% Sweet", "Black Krim"]
