"""Gets a parcel label from the carrier for every new order. Runs beside the web process."""

import logging
import os
import signal
import threading

import httpx

from .db import pool

PAUSE_SECONDS = 20
MOST_TRIES = 6

logger = logging.getLogger("labels")
stopping = threading.Event()


def label_next(carrier: httpx.Client) -> bool:
    """Labels the oldest order that waits for one. False when there is nothing to do."""
    with pool.connection() as db, db.transaction():
        order = db.execute(
            """
            SELECT orders.id, orders.grams, cafes.name, cafes.street, cafes.town, cafes.country
            FROM orders JOIN cafes ON cafes.id = orders.cafe_id
            WHERE orders.label_ref IS NULL AND orders.label_tries < %s
              AND orders.label_after <= now()
            ORDER BY orders.placed_at LIMIT 1 FOR UPDATE OF orders SKIP LOCKED
            """,
            [MOST_TRIES],
        ).fetchone()
        if order is None:
            return False
        reference = str(order.pop("id"))
        try:
            answer = carrier.post(
                "/labels", json=order, headers={"Idempotency-Key": reference}
            ).raise_for_status()
        except httpx.HTTPError as error:
            logger.warning("no label for order %s: %s", reference, type(error).__name__)
            db.execute(
                """
                UPDATE orders SET label_tries = label_tries + 1,
                    label_after = now() + interval '5 minutes' * (label_tries + 1)
                WHERE id = %s
                """,
                [reference],
            )
            return True
        db.execute(
            "UPDATE orders SET label_ref = %s WHERE id = %s", [answer.json()["ref"], reference]
        )
        return True


def main() -> None:
    logging.basicConfig(level=logging.INFO)
    for name in (signal.SIGTERM, signal.SIGINT):
        signal.signal(name, lambda *_: stopping.set())
    pool.open()
    with httpx.Client(
        base_url="https://api.parcel-carrier.example/v2",
        headers={"Authorization": f"Bearer {os.environ['CARRIER_TOKEN']}"},
        timeout=10,
    ) as carrier:
        while not stopping.is_set():
            if not label_next(carrier):
                stopping.wait(PAUSE_SECONDS)
    pool.close()


if __name__ == "__main__":
    main()
