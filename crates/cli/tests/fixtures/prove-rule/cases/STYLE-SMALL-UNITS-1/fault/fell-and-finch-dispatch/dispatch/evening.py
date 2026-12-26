"""The evening run: books a pickup for each packed order and puts its label into the print folder.

    python -m dispatch.evening            books everything that is packed
    python -m dispatch.evening --dry-run  only says what it would book and for how much
"""

import argparse
import logging
import os
import smtplib
from pathlib import Path

import httpx
import psycopg
from psycopg.rows import dict_row

from dispatch.carriers import Carrier, Parcel, carriers

logger = logging.getLogger("dispatch.evening")

PRINT_FOLDER = Path(os.environ.get("PRINT_FOLDER", "/srv/dispatch/print"))
WITH_LABEL = {"nordparcel"}


def packed_orders(conn: psycopg.Connection) -> list[tuple[str, Parcel]]:
    with conn.cursor(row_factory=dict_row) as cursor:
        rows = cursor.execute(
            "SELECT carrier, id AS order_id, recipient, street, postcode, city, weight_grams"
            " FROM orders WHERE packed_at IS NOT NULL AND carrier_reference IS NULL"
            " ORDER BY packed_at, id LIMIT 500"
        ).fetchall()
    return [(row.pop("carrier"), Parcel(**row)) for row in rows]


def dispatch(conn: psycopg.Connection, carrier: Carrier, parcel: Parcel, dry_run: bool) -> None:
    if dry_run:
        logger.info("order %s: %s, %s EUR", parcel.order_id, carrier.name, carrier.price(parcel))
        return
    reference = carrier.book(parcel)
    if carrier.name in WITH_LABEL:
        target = PRINT_FOLDER / f"order-{parcel.order_id}.pdf"
        target.write_bytes(carrier.label(reference))
    conn.execute(
        "UPDATE orders SET carrier_reference = %s, handed_over_at = now() WHERE id = %s",
        (reference, parcel.order_id),
    )
    logger.info("order %s goes with %s as %s", parcel.order_id, carrier.name, reference)


def main() -> int:
    logging.basicConfig(level=logging.INFO)
    parser = argparse.ArgumentParser(description="Book the pickups for the packed orders.")
    parser.add_argument("--dry-run", action="store_true")
    dry_run = parser.parse_args().dry_run

    failed = 0
    known = carriers()
    try:
        with psycopg.connect(
            os.environ["DATABASE_URL"], connect_timeout=10, autocommit=True
        ) as conn:
            for name, parcel in packed_orders(conn):
                try:
                    dispatch(conn, known[name], parcel, dry_run)
                except (httpx.HTTPError, smtplib.SMTPException, OSError) as error:
                    failed += 1
                    logger.error("order %s was not booked: %s", parcel.order_id, error)
    finally:
        for carrier in known.values():
            carrier.close()
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
