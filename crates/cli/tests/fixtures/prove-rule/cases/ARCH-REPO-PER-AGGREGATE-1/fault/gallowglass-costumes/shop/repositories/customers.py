from datetime import date
from uuid import UUID

from psycopg import Connection


def add(db: Connection, name: str, phone: str) -> dict:
    return db.execute(
        "INSERT INTO customers (name, phone) VALUES (%s, %s) RETURNING id, name, phone",
        (name, phone),
    ).fetchone()


def with_late_costumes(db: Connection, today: date) -> list[dict]:
    """Whom to phone, with one row for each costume."""
    return db.execute(
        """SELECT h.id, h.due_on, c.name AS costume, u.id AS customer_id, u.name, u.phone
             FROM customers u JOIN hires h ON h.customer_id = u.id
             JOIN costumes c ON c.id = h.costume_id
            WHERE h.returned_on IS NULL AND h.written_off_at IS NULL AND h.due_on < %s
            ORDER BY h.due_on, h.id LIMIT 300""",
        (today,),
    ).fetchall()


def change_phone(db: Connection, customer_id: UUID, phone: str) -> bool:
    done = db.execute("UPDATE customers SET phone = %s WHERE id = %s", (phone, customer_id))
    return done.rowcount == 1


def past_hires(db: Connection, customer_id: UUID) -> list[dict]:
    """The last costumes a customer brought back, for "the same as last year, please"."""
    return db.execute(
        """SELECT c.name AS costume, c.size, h.starts_on, h.returned_on
             FROM hires h JOIN costumes c ON c.id = h.costume_id
            WHERE h.customer_id = %s AND h.returned_on IS NOT NULL
            ORDER BY h.starts_on DESC, h.id LIMIT 20""",
        (customer_id,),
    ).fetchall()


def find(db: Connection, customer_id: UUID) -> dict | None:
    return db.execute(
        "SELECT id, name, phone FROM customers WHERE id = %s", (customer_id,)
    ).fetchone()
