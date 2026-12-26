"""Gives back the boats of bookings that nobody paid within two hours. Runs every ten minutes."""

import logging
import os

import psycopg

log = logging.getLogger("rental.free_unpaid")

FREE_UNPAID = """
WITH gone AS (
    DELETE FROM bookings
    WHERE paid_at IS NULL AND created_at < now() - interval '2 hours'
    RETURNING landing_id, day, seats, boats
), given_back AS (
    SELECT landing_id, day, seats, sum(boats) AS boats, count(*) AS bookings
    FROM gone GROUP BY landing_id, day, seats
), updated AS (
    UPDATE boat_days SET boats_left = boats_left + given_back.boats
    FROM given_back
    WHERE (boat_days.landing_id, boat_days.day, boat_days.seats)
        = (given_back.landing_id, given_back.day, given_back.seats)
)
SELECT coalesce(sum(bookings), 0) FROM given_back
"""


def main() -> None:
    logging.basicConfig(level=logging.INFO)
    with psycopg.connect(
        os.environ["DATABASE_URL"], connect_timeout=10, options="-c statement_timeout=60000"
    ) as connection:
        row = connection.execute(FREE_UNPAID).fetchone()
    log.info("%s unpaid bookings were given back", row[0] if row else 0)


if __name__ == "__main__":
    main()
