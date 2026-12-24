"""Sends what the web app put in the outbox: emails, texts and the work after a class is cancelled."""

import logging

from app.repos import classes as classes_repo
from app.services import calendar, mailer, outbox, sms

log = logging.getLogger(__name__)

MAX_ATTEMPTS = 6
BATCH = 50


def _email(conn, payload: dict) -> None:
    mailer.send_now(payload["to"], payload["subject"], payload["text"])


def _sms(conn, payload: dict) -> None:
    sms.send(payload["to"], payload["text"])


def _class_cancelled(conn, payload: dict) -> None:
    lesson = classes_repo.get(conn, payload["class_id"])
    booked = conn.execute(
        "WITH gone AS (SELECT id, member_id, status FROM bookings"
        " WHERE class_id = %s AND status IN ('held', 'paid') FOR UPDATE)"
        " UPDATE bookings b SET status = 'cancelled', cancelled_at = now(), updated_at = now()"
        " FROM gone WHERE b.id = gone.id RETURNING gone.member_id, gone.status AS was",
        (payload["class_id"],),
    ).fetchall()
    for booking in booked:
        if booking["was"] == "paid":
            conn.execute(
                "UPDATE members SET credits = credits + 1 WHERE id = %s", (booking["member_id"],)
            )
            conn.execute(
                "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, 1, %s)",
                (booking["member_id"], f"class {payload['class_id']} cancelled"),
            )
    people = conn.execute(
        "SELECT email FROM members WHERE id = ANY(%s)", ([b["member_id"] for b in booked],)
    ).fetchall()
    for person in people:
        outbox.email(
            conn,
            person["email"],
            f"Cancelled: {lesson['title']}",
            f"{lesson['title']} is cancelled ({payload['reason']}). A paid place is back as a credit.",
        )
    if lesson["calendar_event_id"]:
        calendar.remove(lesson["calendar_event_id"])


HANDLERS = {
    "email": _email,
    "sms": _sms,
    "class_cancelled": _class_cancelled,
}


def run(conn) -> None:
    for _ in range(BATCH):
        with conn.transaction():
            row = conn.execute(
                "SELECT id, kind, payload, attempts FROM outbox"
                " WHERE sent_at IS NULL AND attempts < %s AND run_after <= now()"
                " ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED",
                (MAX_ATTEMPTS,),
            ).fetchone()
            if row is None:
                return
            handler = HANDLERS.get(row["kind"])
            if handler is None:
                log.error("outbox %s: nothing handles %s", row["id"], row["kind"])
                conn.execute(
                    "UPDATE outbox SET attempts = %s, note = 'no handler' WHERE id = %s",
                    (MAX_ATTEMPTS, row["id"]),
                )
                continue
            try:
                with conn.transaction():
                    handler(conn, row["payload"])
            except Exception as exc:
                log.warning("outbox %s (%s) not done: %s", row["id"], row["kind"], exc)
                conn.execute(
                    "UPDATE outbox SET attempts = attempts + 1, note = %s,"
                    " run_after = now() + make_interval(secs => %s) WHERE id = %s",
                    (str(exc)[:500], 30 * 2 ** row["attempts"], row["id"]),
                )
            else:
                conn.execute("UPDATE outbox SET sent_at = now() WHERE id = %s", (row["id"],))
