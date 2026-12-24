"""What each instructor earned last month, sent to their Paylane account."""

import logging
from datetime import date, timedelta

from app.services import paylane

log = logging.getLogger(__name__)


def _last_month() -> tuple[date, date]:
    first_of_this = date.today().replace(day=1)
    return (first_of_this - timedelta(days=1)).replace(day=1), first_of_this


def run(conn) -> None:
    month, next_month = _last_month()
    owed = conn.execute(
        "SELECT i.id, i.name, i.paylane_account, sum(c.instructor_fee_cents) AS amount_cents"
        " FROM instructors i JOIN classes c ON c.instructor_id = i.id"
        " WHERE c.status = 'completed' AND c.starts_at >= %s AND c.starts_at < %s"
        " AND i.paylane_account IS NOT NULL"
        " AND NOT EXISTS (SELECT 1 FROM payouts p WHERE p.instructor_id = i.id AND p.month = %s)"
        " GROUP BY i.id",
        (month, next_month, month),
    ).fetchall()
    for row in owed:
        sent = paylane.transfer(
            account=row["paylane_account"],
            amount_cents=row["amount_cents"],
            description=f"Acme Studio classes, {month:%B %Y}",
        )
        conn.execute(
            "INSERT INTO payouts (instructor_id, month, amount_cents, status, paylane_transfer_id)"
            " VALUES (%s, %s, %s, 'sent', %s)",
            (row["id"], month, row["amount_cents"], sent["id"]),
        )
        log.info("paid %s for %s", row["name"], f"{month:%B %Y}")
