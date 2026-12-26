"""The entry barrier: takes plates from the camera, notes the car and prints its ticket.

The camera writes one plate per line to standard input. The barrier opens when the ticket printer
has answered. A car whose ticket can't be printed isn't noted, so the camera can read it again.
"""

import logging
import os
import re
import sys
from datetime import datetime
from uuid import UUID
from zoneinfo import ZoneInfo

import psycopg

logger = logging.getLogger("gate")

GARAGE_ZONE = ZoneInfo("America/Denver")
PRINTER = os.environ.get("TICKET_PRINTER", "/dev/usb/lp0")
PLATE = re.compile(r"^[A-Z0-9]{2,8}$")


def connect() -> psycopg.Connection:
    return psycopg.connect(
        os.environ["DATABASE_URL"],
        autocommit=True,
        connect_timeout=5,
        options="-c timezone=America/Denver -c statement_timeout=5000",
    )


def note_entry(conn: psycopg.Connection, plate: str) -> UUID | None:
    """The new ticket, or nothing when the camera has read a car that is inside already."""
    row = conn.execute(
        """INSERT INTO stays (plate, entered_at) VALUES (%s, now())
           ON CONFLICT (plate) WHERE left_at IS NULL DO NOTHING
           RETURNING ticket""",
        [plate],
    ).fetchone()
    return row[0] if row else None


def print_ticket(ticket: UUID, plate: str) -> None:
    arrived = datetime.now(GARAGE_ZONE)
    lines = [
        "LARCH STREET GARAGE",
        f"{arrived:%b %d, %Y  %I:%M %p}",
        f"Plate {plate}",
        f"Ticket {ticket}",
        "Please pay before you return to your car.",
    ]
    with open(PRINTER, "w", encoding="ascii") as printer:
        printer.write("\n".join(lines) + "\n\n\n")


def main() -> int:
    logging.basicConfig(level=logging.INFO)
    with connect() as conn:
        for line in sys.stdin:
            plate = line.strip().upper()
            if not PLATE.match(plate):
                logger.warning("the camera sent something that is no plate")
                continue
            with conn.transaction():
                ticket = note_entry(conn, plate)
                if ticket is not None:
                    print_ticket(ticket, plate)
            if ticket is None:
                logger.info("a car that is inside was read again")
    return 0


if __name__ == "__main__":
    sys.exit(main())
