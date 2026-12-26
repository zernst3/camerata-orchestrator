"""One invoice a month for every owner whose pets were treated."""

from datetime import date
from itertools import groupby
from operator import itemgetter
from uuid import UUID

from psycopg import Connection

from .visits.records import treatments_between


def month_after(first: date) -> date:
    return date(first.year + first.month // 12, first.month % 12 + 1, 1)


def save_invoice(
    db: Connection, owner_id: UUID, month: date, lines: list[tuple[str, int]]
) -> bool:
    """False when the owner already has an invoice for this month."""
    saved = db.execute(
        """
        INSERT INTO invoices (owner_id, month, total_cents) VALUES (%s, %s, %s)
        ON CONFLICT (owner_id, month) DO NOTHING RETURNING id
        """,
        [owner_id, month, sum(cents for _, cents in lines)],
    ).fetchone()
    if saved is None:
        return False
    with db.cursor() as cursor:
        cursor.executemany(
            "INSERT INTO invoice_lines (invoice_id, position, text, cents) VALUES (%s, %s, %s, %s)",
            [(saved["id"], n, text, cents) for n, (text, cents) in enumerate(lines, start=1)],
        )
    return True


def write_invoices(db: Connection, month: date) -> int:
    """Writes what is still missing for a month that is over, and says how many that were."""
    written = 0
    with db.transaction():
        rows = treatments_between(db, month, month_after(month))
        for owner_id, treated in groupby(rows, key=itemgetter("owner_id")):
            lines = [(f"{row['pet']}: {row['treatment']}", row["cents"]) for row in treated]
            written += save_invoice(db, owner_id, month, lines)
    return written


def open_invoices(db: Connection) -> list[dict[str, object]]:
    return db.execute(
        """
        SELECT invoices.id, invoices.month, invoices.total_cents, owners.name
        FROM invoices JOIN owners ON owners.id = invoices.owner_id
        WHERE invoices.paid_on IS NULL ORDER BY invoices.month, owners.name LIMIT 500
        """
    ).fetchall()
