"""Sends the text messages of the practice. Runs all day as a service beside the booking desk."""

import logging
import signal
import threading
from datetime import datetime
from typing import Any
from zoneinfo import ZoneInfo

import httpx
from psycopg import Connection
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool

from dental.settings import Settings

log = logging.getLogger("dental.reminders")

EVERY_SECONDS = 15
AT_ONCE = 20
MOST_ATTEMPTS = 5
PRACTICE_TIME = ZoneInfo("Europe/London")

TEXTS = {
    "booked": "Your appointment at Millpond Dental is on {when}.",
    "week-before": "A week to go: your appointment at Millpond Dental is on {when}.",
    "day-before": "See you tomorrow at Millpond Dental: {when}. Call us if you can't come.",
}


def text_for(kind: str, starts_at: datetime) -> str:
    when = starts_at.astimezone(PRACTICE_TIME).strftime("%A %d %B at %H:%M")
    return TEXTS[kind].format(when=when)


def next_messages(connection: Connection[DictRow]) -> list[dict[str, Any]]:
    """The messages that are due now, unless they are too late to be of use.

    A second copy of the service passes over the locked ones.
    """
    return connection.execute(
        """
        SELECT m.id, m.kind, a.starts_at, p.mobile
          FROM messages m
          JOIN appointments a ON a.id = m.appointment_id
          JOIN patients p ON p.id = a.patient_id
         WHERE m.sent_at IS NULL
           AND m.due_at BETWEEN now() - interval '6 hours' AND now()
           AND m.attempts < %s
           AND a.cancelled_at IS NULL
           AND p.mobile IS NOT NULL
         ORDER BY m.due_at
         LIMIT %s
           FOR UPDATE OF m SKIP LOCKED
        """,
        (MOST_ATTEMPTS, AT_ONCE),
    ).fetchall()


def send(client: httpx.Client, message: dict[str, Any]) -> str | None:
    """The provider's id of the message, or nothing when it wasn't taken."""
    try:
        answer = client.post(
            "/messages",
            json={
                "to": message["mobile"],
                "text": text_for(message["kind"], message["starts_at"]),
                "reference": f"millpond-{message['id']}",
            },
            headers={"Idempotency-Key": f"millpond-{message['id']}"},
        )
        answer.raise_for_status()
        return str(answer.json()["id"])
    except (httpx.HTTPError, KeyError, ValueError) as error:
        log.warning("message %s was not taken: %s", message["id"], type(error).__name__)
        return None


def send_due(pool: ConnectionPool[Connection[DictRow]], client: httpx.Client) -> int:
    """Sends what is due and says how many messages that were."""
    with pool.connection() as connection:
        messages = next_messages(connection)
        outcomes = [(send(client, message), message["id"]) for message in messages]
        if outcomes:
            with connection.cursor() as cursor:
                cursor.executemany(
                    """
                    UPDATE messages
                       SET attempts = attempts + 1,
                           provider_id = %(provider_id)s,
                           sent_at = CASE WHEN %(provider_id)s::text IS NULL THEN NULL ELSE now() END
                     WHERE id = %(id)s
                    """,
                    [{"provider_id": given, "id": number} for given, number in outcomes],
                )
    return sum(given is not None for given, _ in outcomes)


def main() -> None:
    logging.basicConfig(level=logging.INFO)
    settings = Settings()  # pyright: ignore[reportCallIssue]
    stopped = threading.Event()
    for name in (signal.SIGTERM, signal.SIGINT):
        signal.signal(name, lambda *_: stopped.set())

    pool = ConnectionPool(
        settings.database_url.get_secret_value(),
        connection_class=Connection[DictRow],
        kwargs={"row_factory": dict_row},
        min_size=1,
        max_size=2,
        open=True,
    )
    client = httpx.Client(
        base_url=settings.sms_url,
        headers={"Authorization": f"Bearer {settings.sms_token.get_secret_value()}"},
        timeout=10,
    )
    with pool, client:
        while not stopped.is_set():
            try:
                sent = send_due(pool, client)
                if sent:
                    log.info("%s messages sent", sent)
            except Exception:
                log.exception("a round of messages failed")
            stopped.wait(EVERY_SECONDS)


if __name__ == "__main__":
    main()
