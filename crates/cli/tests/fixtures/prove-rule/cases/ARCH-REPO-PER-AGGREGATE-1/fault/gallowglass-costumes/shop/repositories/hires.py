from datetime import date
from uuid import UUID

from psycopg import Connection


def hirer(db: Connection, customer_id: UUID) -> dict | None:
    """The customer whose name goes on the slip."""
    return db.execute(
        "SELECT id, name, phone FROM customers WHERE id = %s", (customer_id,)
    ).fetchone()


def book(
    db: Connection, costume_id: UUID, customer_id: UUID, starts_on: date, due_on: date
) -> dict | None:
    """Saves a hire at today's price. None when the costume is not on the rails any more.

    The constraint `hires_do_not_overlap` refuses a costume that is out on one of the days.
    """
    return db.execute(
        """INSERT INTO hires (costume_id, customer_id, starts_on, due_on, price_cents)
           SELECT id, %(customer)s, %(starts)s, %(due)s,
                  day_cents * (%(due)s::date - %(starts)s::date + 1)
             FROM costumes WHERE id = %(costume)s AND retired_on IS NULL
           RETURNING id, starts_on, due_on, price_cents""",
        {"costume": costume_id, "customer": customer_id, "starts": starts_on, "due": due_on},
    ).fetchone()


def going_out(db: Connection, day: date) -> list[dict]:
    """What has to be steamed and packed for one day."""
    return db.execute(
        """SELECT h.id, c.name AS costume, c.size, u.name AS customer
             FROM hires h
             JOIN costumes c ON c.id = h.costume_id
             JOIN customers u ON u.id = h.customer_id
            WHERE h.starts_on = %s AND h.returned_on IS NULL
            ORDER BY u.name, c.name LIMIT 300""",
        (day,),
    ).fetchall()


def overdue(db: Connection, today: date) -> list[dict]:
    """Costumes that should be back by now, the longest wait first."""
    return db.execute(
        """SELECT h.id, h.due_on, c.name AS costume, u.id AS customer_id, u.name, u.phone
             FROM hires h
             JOIN costumes c ON c.id = h.costume_id
             JOIN customers u ON u.id = h.customer_id
            WHERE h.due_on < %s AND h.returned_on IS NULL AND h.written_off_at IS NULL
            ORDER BY h.due_on, h.id LIMIT 300""",
        (today,),
    ).fetchall()


def take_back(db: Connection, hire_id: UUID, today: date) -> bool:
    done = db.execute(
        """UPDATE hires SET returned_on = %s
            WHERE id = %s AND returned_on IS NULL AND written_off_at IS NULL""",
        (today, hire_id),
    )
    return done.rowcount == 1


def write_off(db: Connection, hire_id: UUID, today: date) -> bool:
    """Gives a costume up for lost, which also takes it off the rails."""
    done = db.execute(
        """WITH lost AS (
               UPDATE hires SET written_off_at = now()
                WHERE id = %s AND returned_on IS NULL AND written_off_at IS NULL
               RETURNING costume_id
           )
           UPDATE costumes SET retired_on = %s FROM lost WHERE costumes.id = lost.costume_id""",
        (hire_id, today),
    )
    return done.rowcount == 1
