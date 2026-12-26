import sqlite3
from hashlib import sha256

import pytest
from fastapi import HTTPException
from fastapi.testclient import TestClient

from walks.api import Party, app, book_walk, call_off_walk, store
from walks.store import SCHEMA, Member, Store

ROSALIND = Member(id=1, name="Rosalind", is_warden=False)


@pytest.fixture
def walks():
    connection = sqlite3.connect(":memory:", check_same_thread=False)
    connection.executescript(SCHEMA)
    connection.execute("INSERT INTO members (id, name) VALUES (1, 'Rosalind')")
    connection.execute(
        "INSERT INTO sessions VALUES (?, 1, '2099-01-01T00:00:00+00:00')",
        (sha256(b"rosalinds-session").hexdigest(),),
    )
    connection.execute(
        "INSERT INTO walks (id, title, starts_at, places_left)"
        " VALUES (7, 'Swindale Head', '2026-08-01T08:30:00+00:00', 5)"
    )
    connection.commit()
    yield Store(connection)
    connection.close()


@pytest.fixture
def client(walks):
    app.dependency_overrides[store] = lambda: walks
    yield TestClient(app)
    app.dependency_overrides.clear()


def as_rosalind():
    return {"Authorization": "Bearer rosalinds-session"}


def test_my_walks_need_a_session(client):
    assert client.get("/walks/mine").status_code == 401
    assert client.get("/walks/mine", headers={"Authorization": "Bearer x"}).status_code == 401


def test_my_walks_start_empty(client):
    answer = client.get("/walks/mine", headers=as_rosalind())

    assert answer.status_code == 200
    assert answer.json() == []


def test_a_booking_takes_places(walks):
    booked = book_walk(7, ROSALIND, Party(adults=1, children=2), walks)

    assert booked == {"walk": 7, "people": 3}
    assert [walk["title"] for walk in walks.walks_of(ROSALIND)] == ["Swindale Head"]


def test_a_party_that_is_too_big_gets_no_place(walks):
    with pytest.raises(HTTPException) as refused:
        book_walk(7, ROSALIND, Party(adults=3, children=3), walks)

    assert refused.value.status_code == 409
    assert walks.walks_of(ROSALIND) == []


def test_children_need_enough_adults(client, walks):
    party = {"adults": 1, "children": 4}
    answer = client.post("/walks/7/booking", json=party, headers=as_rosalind())

    assert answer.status_code == 422
    assert walks.walks_of(ROSALIND) == []


def test_nobody_books_a_walk_that_is_called_off(walks):
    call_off_walk(7, walks)

    with pytest.raises(HTTPException) as refused:
        book_walk(7, ROSALIND, Party(adults=1, children=0), walks)
    assert refused.value.status_code == 409


def test_a_walk_is_called_off_once(walks):
    assert call_off_walk(7, walks) == {"walk": 7}
    assert walks.is_called_off(7)

    with pytest.raises(HTTPException) as refused:
        call_off_walk(7, walks)
    assert refused.value.status_code == 404


def test_only_a_warden_calls_off_a_walk(client, walks):
    answer = client.post("/walks/7/calling-off", headers=as_rosalind())

    assert answer.status_code == 403
    assert not walks.is_called_off(7)
