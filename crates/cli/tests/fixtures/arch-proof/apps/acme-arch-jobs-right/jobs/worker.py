"""Sends what the web app put in the outbox: emails, texts, the work after a class is cancelled,
refunds of late payments and exports."""

import csv
import io
import logging
import uuid

from app.repos import classes as classes_repo
from app.config import settings
from app.services import analytics, calendar, mailer, outbox, paylane, sms
from app.services.http import session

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


def _track(conn, payload: dict) -> None:
    analytics.track(payload["member_id"], payload["event"], payload["properties"])


def _refund_late_payment(conn, payload: dict) -> None:
    paylane.refund(payload["charge"], payload["amount"], key=f"late-payment-{payload['booking_id']}")
    conn.execute(
        "UPDATE bookings SET paylane_charge_id = %s, updated_at = now() WHERE id = %s",
        (payload["charge"], payload["booking_id"]),
    )


def _export_bookings(conn, payload: dict) -> None:
    out = io.StringIO()
    writer = csv.writer(out)
    writer.writerow(["booking", "email", "class", "studio", "starts", "status", "paid with", "booked"])
    with conn.cursor(name="export_bookings") as cur:
        cur.execute(
            "SELECT b.id, m.email, c.title, s.name AS studio, c.starts_at, b.status, b.paid_with,"
            " b.created_at FROM bookings b JOIN members m ON m.id = b.member_id"
            " JOIN classes c ON c.id = b.class_id JOIN studios s ON s.id = c.studio_id ORDER BY b.id"
        )
        for row in cur:
            writer.writerow(
                [row["id"], row["email"], row["title"], row["studio"], row["starts_at"].isoformat(),
                 row["status"], row["paid_with"] or "", row["created_at"].isoformat()]
            )
    name = f"exports/bookings-{uuid.uuid4()}.csv"
    url = f"https://{settings.backup_bucket}.storage.example/{name}"
    res = session.put(url, data=out.getvalue().encode(), headers={"Content-Type": "text/csv"}, timeout=120)
    res.raise_for_status()
    outbox.email(conn, payload["to"], "Your bookings export", f"The file is ready: {url}")


HANDLERS = {
    "email": _email,
    "sms": _sms,
    "class.cancelled": _class_cancelled,
    "refund.late_payment": _refund_late_payment,
    "export.bookings": _export_bookings,
    "track": _track,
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
