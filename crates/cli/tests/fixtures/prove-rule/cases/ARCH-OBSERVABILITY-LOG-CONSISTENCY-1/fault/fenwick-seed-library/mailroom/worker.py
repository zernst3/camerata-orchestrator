"""The mail room of the Fenwick seed library.

Runs all day beside the website. It takes parcels of seeds that members have asked for, buys the
postage, prints the label on the desk printer and marks the parcel as packed.
"""

import os
import signal
import socket
import sys
import threading
from dataclasses import dataclass
from uuid import UUID

import httpx
import psycopg
import structlog
from psycopg.rows import class_row

IDLE_SECONDS = 15
MOST_TRIES = 5
PRINTER_PORT = 9100

log = structlog.get_logger("mailroom")
stopping = threading.Event()


@dataclass(frozen=True)
class Settings:
    database_url: str
    postage_url: str
    postage_key: str
    printer_host: str


@dataclass(frozen=True)
class Parcel:
    id: UUID
    member_name: str
    street: str
    postcode: str
    city: str
    grams: int
    tries: int
    tracking_code: str | None
    label_path: str | None


def read_settings() -> Settings:
    names = ("DATABASE_URL", "POSTAGE_URL", "POSTAGE_KEY", "PRINTER_HOST")
    missing = [name for name in names if not os.environ.get(name)]
    if missing:
        print(f"mailroom: please set {', '.join(missing)}", file=sys.stderr)
        sys.exit(2)
    return Settings(*(os.environ[name] for name in names))


def set_up_logging() -> None:
    structlog.configure(
        processors=[
            structlog.contextvars.merge_contextvars,
            structlog.processors.add_log_level,
            structlog.processors.TimeStamper(fmt="iso", utc=True),
            structlog.processors.format_exc_info,
            structlog.processors.JSONRenderer(),
        ],
    )


def next_parcel(conn: psycopg.Connection) -> Parcel | None:
    """Takes the oldest parcel that is due and counts the try, also when the program is stopped."""
    with conn.transaction(), conn.cursor(row_factory=class_row(Parcel)) as cursor:
        cursor.execute(
            "UPDATE parcels"
            " SET tries = tries + 1, due_at = now() + interval '10 minutes' * (tries + 1)"
            " WHERE id = (SELECT id FROM parcels"
            "   WHERE packed_at IS NULL AND tries < %s AND due_at <= now()"
            "   ORDER BY due_at LIMIT 1 FOR UPDATE SKIP LOCKED)"
            " RETURNING id, member_name, street, postcode, city, grams, tries,"
            "   tracking_code, label_path",
            (MOST_TRIES,),
        )
        return cursor.fetchone()


def buy_postage(postage: httpx.Client, parcel: Parcel) -> tuple[str, str]:
    """Buys a label. The parcel's id is the key, so a second try gets the first label again."""
    answer = postage.post(
        "/v1/labels",
        headers={"Idempotency-Key": str(parcel.id)},
        json={
            "to": {
                "name": parcel.member_name,
                "street": parcel.street,
                "postcode": parcel.postcode,
                "city": parcel.city,
            },
            "grams": parcel.grams,
            "format": "zpl",
        },
    )
    answer.raise_for_status()
    label = answer.json()
    return label["tracking_code"], label["label_path"]


def print_label(printer_host: str, label: bytes) -> None:
    with socket.create_connection((printer_host, PRINTER_PORT), timeout=10) as printer:
        printer.sendall(label)


def pack(
    conn: psycopg.Connection, postage: httpx.Client, printer_host: str, parcel: Parcel
) -> None:
    tracking_code, label_path = parcel.tracking_code, parcel.label_path
    if tracking_code is None or label_path is None:
        tracking_code, label_path = buy_postage(postage, parcel)
        conn.execute(
            "UPDATE parcels SET tracking_code = %s, label_path = %s WHERE id = %s",
            (tracking_code, label_path, parcel.id),
        )
        log.info("postage bought", tracking_code=tracking_code)
    label = postage.get(label_path)
    label.raise_for_status()
    print_label(printer_host, label.content)
    conn.execute("UPDATE parcels SET packed_at = now() WHERE id = %s", (parcel.id,))
    log.info("label printed", grams=parcel.grams)


def work(conn: psycopg.Connection, postage: httpx.Client, printer_host: str) -> None:
    while not stopping.is_set():
        parcel = next_parcel(conn)
        if parcel is None:
            stopping.wait(IDLE_SECONDS)
            continue
        with structlog.contextvars.bound_contextvars(parcel=str(parcel.id), attempt=parcel.tries):
            try:
                pack(conn, postage, printer_host, parcel)
            except httpx.HTTPError:
                log.exception("the postage service didn't answer as expected")
            except OSError as error:
                print(f"the label printer can't be reached: {error}")
            if parcel.tries == MOST_TRIES:
                log.warning("last try for this parcel, the desk takes over if it isn't packed")


def stop(_signal: int, _frame: object) -> None:
    stopping.set()


def main() -> None:
    settings = read_settings()
    set_up_logging()
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    log.info("mail room open", printer=settings.printer_host)
    with (
        psycopg.connect(settings.database_url, autocommit=True, connect_timeout=5) as conn,
        httpx.Client(
            base_url=settings.postage_url,
            headers={"Authorization": f"Bearer {settings.postage_key}"},
            timeout=20,
        ) as postage,
    ):
        work(conn, postage, settings.printer_host)
    log.info("mail room closed")


if __name__ == "__main__":
    main()
