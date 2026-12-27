import hashlib
import os
import sqlite3
from datetime import date, timedelta
from pathlib import Path
from types import SimpleNamespace

import pytest

os.environ.setdefault("DATABASE_FILE", "unused.db")
os.environ.setdefault("OPENAI_API_KEY", "for-the-tests")
os.environ.setdefault("CLAIMS_MODEL", "for-the-tests")
os.environ.setdefault("NOTES_MODEL", "for-the-tests")

from fastapi.testclient import TestClient

from parcel import claims

SCHEMA = Path(__file__).parent.parent / "schema.sql"
ANNE = {"Authorization": "Bearer anne"}


def day(days_ago: int) -> str:
    return (date.today() - timedelta(days=days_ago)).isoformat()


@pytest.fixture
def shop(tmp_path, monkeypatch):
    """Anne has order 1, which came late, and order 2, which came in time. Order 3 is Ben's."""
    file = tmp_path / "shop.db"
    db = sqlite3.connect(file)
    db.executescript(SCHEMA.read_text())
    db.execute("INSERT INTO customers VALUES (1, 'anne@example.com'), (2, 'ben@example.com')")
    db.execute(
        "INSERT INTO sessions VALUES (?, 1, datetime('now', '+1 day'))",
        [hashlib.sha256(b"anne").hexdigest()],
    )
    db.executemany(
        "INSERT INTO orders (id, customer_id, promised_on, delivered_on) VALUES (?, ?, ?, ?)",
        [(1, 1, day(6), day(2)), (2, 1, day(6), day(6)), (3, 2, day(6), day(2)), (4, 1, day(50), day(49))],
    )
    db.commit()
    monkeypatch.setattr(claims.settings, "database_file", str(file))
    yield TestClient(claims.app)
    db.close()


def model_says(monkeypatch, reason: str) -> None:
    decided = SimpleNamespace(output_parsed=claims.Decision(reason=reason))
    monkeypatch.setattr(claims.openai.responses, "parse", lambda **_: decided)


def report(shop: TestClient, order: int):
    return shop.post(f"/orders/{order}/claim", json={"text": "About my parcel."}, headers=ANNE)


@pytest.mark.parametrize(
    ("order", "reason", "gets_one"),
    [(1, "damaged", True), (1, "missing", True), (1, "late", True), (2, "late", False), (1, "none", False)],
)
def test_who_gets_a_voucher(shop, monkeypatch, order, reason, gets_one):
    model_says(monkeypatch, reason)
    answer = report(shop, order)
    assert answer.status_code == 201
    assert (answer.json()["voucher"] is not None) == gets_one
    assert len(shop.get("/vouchers", headers=ANNE).json()) == int(gets_one)


def test_one_voucher_for_an_order(shop, monkeypatch):
    model_says(monkeypatch, "damaged")
    assert report(shop, 1).status_code == 201
    assert report(shop, 1).status_code == 409
    assert [v["cents"] for v in shop.get("/vouchers", headers=ANNE).json()] == [800]


@pytest.mark.parametrize("order", [3, 4, 99])
def test_only_own_orders_of_the_last_weeks(shop, monkeypatch, order):
    model_says(monkeypatch, "damaged")
    assert report(shop, order).status_code == 404


def test_three_tries(shop, monkeypatch):
    model_says(monkeypatch, "none")
    assert [report(shop, 2).status_code for _ in range(4)] == [201, 409, 409, 404]


def test_nobody_without_a_session(shop):
    assert shop.post("/orders/1/claim", json={"text": "About my parcel."}).status_code == 401


# What customers really wrote, with the reason the office gave. Run it when the prompt or the model
# changes: ASK_THE_MODEL=1 CLAIMS_MODEL=... OPENAI_API_KEY=... pytest -k real_letters
LETTERS = [
    ("The big bowl arrived in three pieces.", "damaged"),
    ("There is a hairline crack in the glaze of one mug, on the inside.", "damaged"),
    ("Four plates on the bill, three in the box.", "missing"),
    ("The lid of the teapot wasn't in the parcel, the pot is lovely.", "missing"),
    ("All good, but it came nine days after the birthday.", "late"),
    ("The blue is much darker than on your page, I don't like it.", "none"),
    ("If it had been broken I would want my money back. It wasn't.", "none"),
    ("Can I put the plates into the oven?", "none"),
]


@pytest.mark.skipif("ASK_THE_MODEL" not in os.environ, reason="asks the real model")
@pytest.mark.parametrize(("text", "reason"), LETTERS)
def test_real_letters(text, reason):
    assert claims.what_went_wrong(text) == reason
