"""The workshop's side: its worker takes the jobs and sends the cutting plans to the saw."""

import logging

import httpx
import psycopg
from rq import Worker

from shop.common import DATABASE_URL, SAW_URL, redis

logger = logging.getLogger("shop.workshop")

SAW_TIMEOUT_SECONDS = 30

CUTTING_QUEUE = "frame-cutting"


def send_to_saw(reference: str, lengths_mm: list[int]) -> None:
    # The saw keeps one plan for each reference, so a repeated job replaces its own plan.
    answer = httpx.put(
        f"{SAW_URL}/plans/{reference}",
        json={"lengths_mm": lengths_mm},
        timeout=SAW_TIMEOUT_SECONDS,
    )
    answer.raise_for_status()


def cut_frame(order_id: int) -> None:
    with psycopg.connect(DATABASE_URL, connect_timeout=10) as conn:
        order = conn.execute(
            "SELECT width_mm, height_mm FROM orders WHERE id = %s", (order_id,)
        ).fetchone()
    if order is None:
        logger.warning("order %s is gone, nothing to cut", order_id)
        return
    width, height = order
    send_to_saw(f"order-{order_id}", [width, width, height, height])


def cut_repair_part(repair_id: int) -> None:
    with psycopg.connect(DATABASE_URL, connect_timeout=10) as conn:
        repair = conn.execute(
            "SELECT p.lengths_mm FROM repairs r JOIN repair_parts p ON p.name = r.part"
            " WHERE r.id = %s",
            (repair_id,),
        ).fetchone()
    if repair is None:
        logger.warning("repair %s is gone, nothing to cut", repair_id)
        return
    send_to_saw(f"repair-{repair_id}", repair[0])


def main() -> None:
    logging.basicConfig(level=logging.INFO)
    Worker([CUTTING_QUEUE], connection=redis).work()


if __name__ == "__main__":
    main()
