"""Look up orders that stayed open, because the answer or the program was lost on the way."""

import logging
import os
import sys

import httpx
import psycopg
from psycopg import sql

from .services import COURIER, INSURER, Service

logger = logging.getLogger("settle")

ORDERS = {"policies": INSURER, "pickups": COURIER}


def settle(conn: psycopg.Connection, table: str, service: Service) -> None:
    """An order they don't know after two hours never reached them."""
    waiting = conn.execute(
        sql.SQL(
            """SELECT id, ordered_at < now() - interval '2 hours' FROM {}
                WHERE state = 'pending' AND ordered_at < now() - interval '2 minutes'
                ORDER BY ordered_at LIMIT 100"""
        ).format(sql.Identifier(table))
    ).fetchall()
    for order_id, is_old in waiting:
        number = service.find(str(order_id))
        if number is None and not is_old:
            continue
        conn.execute(
            sql.SQL(
                "UPDATE {} SET state = %s, outside_number = %s WHERE id = %s AND state = 'pending'"
            ).format(sql.Identifier(table)),
            ["done" if number else "failed", number, order_id],
        )
        logger.info("%s %s is settled", table, order_id)


def main() -> int:
    logging.basicConfig(level=logging.INFO)
    failed = False
    with psycopg.connect(os.environ["DATABASE_URL"], autocommit=True) as conn:
        for table, service in ORDERS.items():
            try:
                settle(conn, table, service)
            except httpx.HTTPError as error:
                logger.error("%s could not be looked up: %s", table, type(error).__name__)
                failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
