"""Work for the worker: a row in the outbox, sent by `jobs.worker` after the answer is given."""

from psycopg.types.json import Jsonb


def enqueue(conn, kind: str, payload: dict) -> None:
    conn.execute("INSERT INTO outbox (kind, payload) VALUES (%s, %s)", (kind, Jsonb(payload)))


def email(conn, to: str, subject: str, text: str) -> None:
    enqueue(conn, "email", {"to": to, "subject": subject, "text": text})
