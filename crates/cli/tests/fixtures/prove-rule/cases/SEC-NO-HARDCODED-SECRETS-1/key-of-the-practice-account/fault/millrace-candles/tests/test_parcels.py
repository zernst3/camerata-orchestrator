"""Which parcels are booked, against a real database and a stand-in for the carrier."""

import os
from collections.abc import Iterator
from uuid import UUID, uuid4

import psycopg
import pytest

from carrier.booking import book_all, waiting_parcels
from carrier.corvane import CorvaneRefused, Label, Parcel

TABLE = """
    CREATE TEMP TABLE parcels (
        id uuid PRIMARY KEY, order_number text NOT NULL, recipient text NOT NULL,
        street text NOT NULL, postcode text NOT NULL, town text NOT NULL, country text NOT NULL,
        grams integer NOT NULL, packed_at timestamptz, booked_at timestamptz,
        shipment text, tracking_number text, refused_code text
    )
"""


class CarrierOnPaper:
    def book(self, parcel: Parcel) -> Label:
        if parcel.postcode == "nowhere":
            raise CorvaneRefused("postcode")
        return Label(
            shipment=f"s-{parcel.order_number}", tracking_number=parcel.order_number
        )


@pytest.fixture
def db() -> Iterator[psycopg.Connection]:
    with psycopg.connect(os.environ["DATABASE_URL"], autocommit=True) as connection:
        connection.execute(TABLE)
        yield connection


def add(
    db: psycopg.Connection, number: str, postcode: str = "HX7 8AB", packed: bool = True
) -> UUID:
    parcel = uuid4()
    db.execute(
        """
        INSERT INTO parcels (id, order_number, recipient, street, postcode, town, country,
                             grams, packed_at)
        VALUES (%s, %s, 'Wilma Example', '1 Mill Lane', %s, 'Millrace', 'GB', 850,
                CASE WHEN %s THEN now() END)
        """,
        (parcel, number, postcode, packed),
    )
    return parcel


def test_only_packed_parcels_are_booked(db: psycopg.Connection) -> None:
    add(db, "1001")
    add(db, "1002", packed=False)
    assert book_all(db, CarrierOnPaper()) == (1, 0)
    assert waiting_parcels(db) == []


def test_a_refused_parcel_keeps_the_code_and_is_not_sent_again(
    db: psycopg.Connection,
) -> None:
    refused = add(db, "1003", postcode="nowhere")
    assert book_all(db, CarrierOnPaper()) == (0, 1)
    row = db.execute(
        "SELECT refused_code FROM parcels WHERE id = %s", (refused,)
    ).fetchone()
    assert row == ("postcode",)
    assert waiting_parcels(db) == []
