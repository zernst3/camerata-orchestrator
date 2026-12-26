"""Monthly bills of the Brightwater energy cooperative.

The network operator drops one file for each meter into the inbox: what the household drew from
the grid, quarter hour by quarter hour. The exchange publishes one file with a price for each
quarter hour of the year. The run multiplies the two and stores one bill for each meter. The
scheduler of the billing server starts it in the night of the second day of each month:

    python -m billing.monthly 2026-03
"""

import argparse
import csv
import logging
import os
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import UTC, date, datetime
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

import psycopg

logger = logging.getLogger("billing.monthly")

INBOX = Path(os.environ.get("METER_INBOX", "/srv/billing/inbox"))
PRICES = Path(os.environ.get("PRICE_FOLDER", "/srv/billing/prices"))

CENT = Decimal("0.01")
GRID_FEE_PER_KWH = Decimal("0.0915")
BASE_FEE = Decimal("9.80")


class BadFile(Exception):
    """A file that can't be billed. The text says why."""


@dataclass(frozen=True)
class Reading:
    at: datetime
    kwh: Decimal


@dataclass(frozen=True)
class Meter:
    number: str
    readings: list[Reading]


@dataclass(frozen=True)
class Bill:
    meter: str
    month: date
    kwh: Decimal
    energy: Decimal
    grid: Decimal
    total: Decimal


def rows_of(path: Path, columns: set[str]) -> Iterator[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as file:
        reader = csv.DictReader(file, delimiter=";")
        missing = columns - set(reader.fieldnames or [])
        if missing:
            raise BadFile(f"{path.name}: no column {', '.join(sorted(missing))}")
        yield from reader


def read_meter(path: Path) -> Meter:
    readings = []
    for row in rows_of(path, {"at", "kwh"}):
        try:
            at = datetime.fromisoformat(row["at"]).astimezone(UTC)
            readings.append(Reading(at, Decimal(row["kwh"])))
        except (TypeError, ValueError, ArithmeticError) as error:
            raise BadFile(f"{path.name}: can't read {row}") from error
    if not readings:
        raise BadFile(f"{path.name}: no readings")
    return Meter(path.stem, readings)


def read_prices(year: int) -> dict[datetime, Decimal]:
    """The price of a kilowatt hour for each quarter hour of the year, 35,040 lines."""
    path = PRICES / f"day-ahead-{year}.csv"
    prices = {}
    for row in rows_of(path, {"from", "eur_per_mwh"}):
        try:
            at = datetime.fromisoformat(row["from"]).astimezone(UTC)
            prices[at] = Decimal(row["eur_per_mwh"]) / 1000
        except (TypeError, ValueError, ArithmeticError) as error:
            raise BadFile(f"{path.name}: can't read {row}") from error
    return prices


def euros(amount: Decimal) -> Decimal:
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def bill_for(meter: Meter, prices: dict[datetime, Decimal], month: date) -> Bill:
    kwh = Decimal(0)
    energy = Decimal(0)
    for reading in meter.readings:
        price = prices.get(reading.at)
        if price is None:
            raise BadFile(f"{meter.number}: no price for {reading.at.isoformat()}")
        kwh += reading.kwh
        energy += reading.kwh * price
    energy = euros(energy)
    grid = euros(kwh * GRID_FEE_PER_KWH)
    return Bill(meter.number, month, kwh, energy, grid, energy + grid + BASE_FEE)


def meters_of(month: date) -> tuple[list[Meter], list[str]]:
    """The meters that sent a readable file for the month, and what was wrong with the others."""
    meters = []
    problems = []
    for path in sorted((INBOX / f"{month:%Y-%m}").glob("*.csv")):
        try:
            meters.append(read_meter(path))
        except BadFile as error:
            problems.append(str(error))
    return meters, problems


def bills_of(meters: list[Meter], month: date) -> tuple[list[Bill], list[str]]:
    bills = []
    problems = []
    prices = read_prices(month.year) if meters else {}
    for meter in meters:
        try:
            bills.append(bill_for(meter, prices, month))
        except BadFile as error:
            problems.append(str(error))
    return bills, problems


def store(conn: psycopg.Connection, bills: list[Bill]) -> None:
    """Store the bills. A second run for the same month replaces those that weren't sent yet."""
    with conn.cursor() as cursor:
        cursor.executemany(
            "INSERT INTO bills (meter_number, month, kwh, energy, grid, base, total)"
            " VALUES (%s, %s, %s, %s, %s, %s, %s)"
            " ON CONFLICT (meter_number, month) DO UPDATE"
            " SET kwh = excluded.kwh, energy = excluded.energy, grid = excluded.grid,"
            "     base = excluded.base, total = excluded.total"
            " WHERE bills.sent_at IS NULL",
            [
                (b.meter, b.month, b.kwh, b.energy, b.grid, BASE_FEE, b.total)
                for b in bills
            ],
        )


def month_from(text: str) -> date:
    try:
        return datetime.strptime(text, "%Y-%m").date()
    except ValueError:
        raise argparse.ArgumentTypeError("write the month as 2026-03") from None


def main() -> int:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    parser = argparse.ArgumentParser(description="Write the bills of one month.")
    parser.add_argument("month", type=month_from)
    month = parser.parse_args().month

    meters, unread = meters_of(month)
    bills, unbilled = bills_of(meters, month)
    with psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=10) as conn:
        store(conn, bills)

    for problem in unread + unbilled:
        logger.warning("no bill: %s", problem)
    logger.info("%s bills for %s", len(bills), f"{month:%Y-%m}")
    return 1 if unread or unbilled else 0


if __name__ == "__main__":
    raise SystemExit(main())
