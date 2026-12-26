"""The yearly figures for the dental board. The office starts this by hand each January."""

import argparse
import csv
import sys

import psycopg

from dental.settings import Settings


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("year", type=int)
    year = parser.parse_args().year
    settings = Settings()  # pyright: ignore[reportCallIssue]

    out = csv.writer(sys.stdout)
    out.writerow(["treatment", "booked", "cancelled"])
    with psycopg.connect(settings.database_url.get_secret_value()) as connection:
        rows = connection.execute(
            """
            SELECT treatment, count(*), count(cancelled_at)
              FROM appointments
             WHERE extract(year FROM created_at) = %s
             GROUP BY treatment
             ORDER BY treatment
            """,
            (year,),
        )
        out.writerows(rows)


if __name__ == "__main__":
    main()
