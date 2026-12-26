import os
from uuid import uuid4

import pytest
from sqlalchemy import create_engine, text

from millrace.app import create_app, seats_asked_for


@pytest.fixture
def concert():
    engine = create_engine(os.environ["TEST_DATABASE_URL"])
    concert_id = uuid4()
    with engine.begin() as connection:
        connection.execute(
            text("INSERT INTO concerts VALUES (:id, 'Schubert, Octet', '2027-02-06T19:30Z')"),
            {"id": concert_id},
        )
        connection.execute(
            text("INSERT INTO seats VALUES (:id, 'A1'), (:id, 'A2')"), {"id": concert_id}
        )
    yield create_app(engine).test_client(), f"/concerts/{concert_id}"
    engine.dispose()


def test_a_held_seat_is_no_longer_free(concert):
    client, address = concert
    assert client.post(f"{address}/holds", json={"seats": ["A1"]}).status_code == 201
    assert client.get(f"{address}/seats").json == {"seats": ["A2"]}


def test_nobody_else_gets_a_held_seat(concert):
    client, address = concert
    client.post(f"{address}/holds", json={"seats": ["A1"]})
    assert client.post(f"{address}/holds", json={"seats": ["A2", "A1"]}).status_code == 409
    assert client.get(f"{address}/seats").json == {"seats": ["A2"]}


@pytest.mark.parametrize("form", [None, {}, {"seats": []}, {"seats": ["A1", "A1"]}, {"seats": [7]}])
def test_a_request_without_proper_seats_is_refused(form):
    assert seats_asked_for(form) is None
