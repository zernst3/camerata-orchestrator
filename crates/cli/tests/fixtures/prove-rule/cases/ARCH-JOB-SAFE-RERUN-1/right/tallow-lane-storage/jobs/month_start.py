"""The work of the first day of each month at Tallow Lane Storage.

Customers rent units by the month. Early on the first, contracts that were given notice end, the
rent goes on the customers' accounts, the website learns how many units are free, and customers who
are behind get a reminder. The bank import in the office takes payments off the accounts again.

    python -m jobs.month_start
    python -m jobs.month_start --month 2026-11
"""

import argparse
import logging
import sys
from collections.abc import Iterator
from datetime import date, datetime
from typing import Any
from zoneinfo import ZoneInfo

import psycopg
import resend
from psycopg.rows import DictRow, dict_row
from pydantic_settings import BaseSettings
from resend.exceptions import ResendError

logger = logging.getLogger("month_start")

PAGE = 200

Connection = psycopg.Connection[DictRow]


class Settings(BaseSettings):
    database_url: str
    resend_api_key: str
    mail_from: str
    office_mail: str


def first_of_month(text: str) -> date:
    return datetime.strptime(text, "%Y-%m").date()


def this_month() -> date:
    return datetime.now(ZoneInfo("Europe/Dublin")).date().replace(day=1)


def charge_rent(conn: Connection, month: date) -> int:
    """Put the rent of the month on the account of every customer with a running contract."""
    charged = conn.execute(
        """WITH due AS (
             INSERT INTO rents (contract_id, account_id, month, cents)
             SELECT id, account_id, %(month)s, rent_cents FROM contracts
              WHERE status = 'running' AND first_day <= %(month)s
             ON CONFLICT (contract_id, month) DO NOTHING
             RETURNING account_id, cents)
           UPDATE accounts a SET owed_cents = a.owed_cents + rent.cents
             FROM (SELECT account_id, sum(cents) AS cents FROM due GROUP BY account_id) rent
            WHERE a.id = rent.account_id""",
        {"month": month},
    )
    return charged.rowcount


def end_contracts(conn: Connection, month: date) -> int:
    """Close the contracts whose last day is over. Their units can be rented again."""
    ended = conn.execute(
        "UPDATE contracts SET status = 'ended' WHERE status = 'running' AND last_day < %s",
        (month,),
    )
    return ended.rowcount


def count_free_units(conn: Connection) -> int:
    """Write the number of free units of each site, which the website shows."""
    counted = conn.execute(
        """UPDATE sites s SET free_units = (
             SELECT count(*) FROM units u
              WHERE u.site_id = s.id AND u.in_use
                AND NOT EXISTS (SELECT 1 FROM contracts c
                                 WHERE c.unit_id = u.id AND c.status = 'running'))"""
    )
    return counted.rowcount


def accounts_behind(conn: Connection, month: date) -> Iterator[dict[str, Any]]:
    """Customers who owe something from before this month and weren't reminded in it.

    `paid_until` is the first day that isn't paid yet.
    """
    last_id = 0
    while True:
        page = conn.execute(
            """SELECT id, name, email FROM accounts
                WHERE id > %s AND owed_cents > 0 AND paid_until < %s
                  AND (reminded_for IS NULL OR reminded_for < %s)
                ORDER BY id LIMIT %s""",
            (last_id, month, month, PAGE),
        ).fetchall()
        if not page:
            return
        yield from page
        last_id = page[-1]["id"]


def send_reminders(conn: Connection, month: date, mail_from: str) -> tuple[int, int]:
    """Mail each customer who is behind. Returns how many were sent and how many are still open."""
    sent = still_open = 0
    for account in accounts_behind(conn, month):
        taken = conn.execute(
            """UPDATE accounts SET reminded_for = %s
                WHERE id = %s AND owed_cents > 0
                  AND (reminded_for IS NULL OR reminded_for < %s)""",
            (month, account["id"], month),
        )
        if taken.rowcount == 0:
            continue
        mail: resend.Emails.SendParams = {
            "from": mail_from,
            "to": account["email"],
            "subject": "Your storage unit: a payment is missing",
            "text": (
                f"Hello {account['name']},\n\n"
                "we haven't received your last rent yet. You can see what is open and pay it under\n"
                "https://tallowlane.example/account.\n\nTallow Lane Storage"
            ),
        }
        try:
            resend.Emails.send(mail, {"idempotency_key": f"behind-{account['id']}-{month}"})
        except ResendError as error:
            if int(error.code) in (400, 422):
                logger.error("reminder to account %s refused: %s", account["id"], error.error_type)
                continue
            logger.warning("reminder to account %s not sent: %s", account["id"], error.error_type)
            conn.execute(
                "UPDATE accounts SET reminded_for = NULL WHERE id = %s AND reminded_for = %s",
                (account["id"], month),
            )
            still_open += 1
            continue
        sent += 1
    return sent, still_open


def tell_office(settings: Settings, month: date, lines: list[str]) -> None:
    resend.Emails.send(
        {
            "from": settings.mail_from,
            "to": settings.office_mail,
            "subject": f"First of the month: {month:%B %Y}",
            "text": "\n".join(lines),
        }
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="The work of the first day of a month.")
    parser.add_argument("--month", type=first_of_month, default=None, help="for example 2026-11")
    month: date = parser.parse_args().month or this_month()

    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    settings = Settings()  # type: ignore[call-arg]
    resend.api_key = settings.resend_api_key

    with Connection.connect(
        settings.database_url, autocommit=True, row_factory=dict_row, connect_timeout=10
    ) as conn:
        ended = end_contracts(conn, month)
        charged = charge_rent(conn, month)
        sites = count_free_units(conn)
        logger.info("%s contracts ended, %s accounts charged, %s sites", ended, charged, sites)
        reminded, still_open = send_reminders(conn, month, settings.mail_from)

    logger.info("%s reminders sent, %s still open", reminded, still_open)
    if still_open:
        return 1
    tell_office(
        settings,
        month,
        [
            f"Contracts that ended in this run: {ended}",
            f"Accounts with new rent in this run: {charged}",
            f"Reminders sent in this run: {reminded}",
        ],
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
