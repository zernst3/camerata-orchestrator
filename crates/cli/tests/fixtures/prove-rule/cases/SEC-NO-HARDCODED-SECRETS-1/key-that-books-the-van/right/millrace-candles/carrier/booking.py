"""Books the packed parcels of the day with the carrier. Runs once every working afternoon."""

import logging
import os
import sys

import httpx
import psycopg
from psycopg.rows import class_row

from carrier.corvane import Corvane, CorvaneRefused, Label, Parcel

logger = logging.getLogger("carrier.booking")

PARCELS_OF_A_DAY = 400

WAITING = """
    SELECT id, order_number, recipient, street, postcode, town, country, grams
      FROM parcels
     WHERE packed_at IS NOT NULL AND tracking_number IS NULL AND refused_code IS NULL
     ORDER BY packed_at, id
     LIMIT %s
"""


def waiting_parcels(db: psycopg.Connection) -> list[Parcel]:
    with db.cursor(row_factory=class_row(Parcel)) as cursor:
        return cursor.execute(WAITING, (PARCELS_OF_A_DAY,)).fetchall()


def keep_label(db: psycopg.Connection, parcel: Parcel, label: Label) -> None:
    db.execute(
        """
        UPDATE parcels
           SET shipment = %s, tracking_number = %s, booked_at = now()
         WHERE id = %s AND tracking_number IS NULL
        """,
        (label.shipment, label.tracking_number, parcel.id),
    )


def keep_refusal(db: psycopg.Connection, parcel: Parcel, code: str) -> None:
    db.execute("UPDATE parcels SET refused_code = %s WHERE id = %s", (code, parcel.id))


def book_all(db: psycopg.Connection, corvane: Corvane) -> tuple[int, int]:
    """Book what is waiting. Returns how many got a label and how many did not."""
    booked = missed = 0
    for parcel in waiting_parcels(db):
        try:
            label = corvane.book(parcel)
        except CorvaneRefused as refused:
            keep_refusal(db, parcel, refused.code)
            logger.warning("order %s refused: %s", parcel.order_number, refused.code)
            missed += 1
        except httpx.HTTPError as error:
            # Stays without a label, so the next run books it under the same key.
            logger.error(
                "order %s not booked: %s", parcel.order_number, type(error).__name__
            )
            missed += 1
        else:
            keep_label(db, parcel, label)
            booked += 1
    return booked, missed


def main() -> int:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s %(message)s")
    with (
        psycopg.connect(os.environ["DATABASE_URL"], autocommit=True) as db,
        Corvane.from_environment() as corvane,
    ):
        booked, missed = book_all(db, corvane)
    logger.info("%d parcels booked, %d left over", booked, missed)
    return 1 if missed else 0


if __name__ == "__main__":
    sys.exit(main())
