"""Upkeep the worker runs on a schedule: holds, classes, the waiting list, refunds, calendars,
memberships, numbers and the nightly copy of the bookings."""

import csv
import io
import logging
import time
from datetime import UTC, date, datetime, timedelta

import requests
from apscheduler.triggers.cron import CronTrigger
from apscheduler.triggers.interval import IntervalTrigger

from app.config import settings
from app.services import billing, calendar, outbox, paylane
from app.services.http import session

log = logging.getLogger(__name__)

PAST_DUE_DAYS = 14
OFFER_HOURS_BEFORE = 2
CALENDAR_BATCH = 100
FEED_DAYS = 60
FEED_SECONDS = 15
COPY_TRIES = 5


# ── Holds and classes ──────────────────────────────────────────────────────────────────────


def release_unpaid_holds(conn) -> None:
    """A held place not paid in time goes back to the class."""
    with conn.transaction():
        released = conn.execute(
            "UPDATE bookings SET status = 'released', updated_at = now()"
            " WHERE status = 'held' AND hold_until < now() RETURNING class_id"
        ).fetchall()
        per_class: dict[int, int] = {}
        for row in released:
            per_class[row["class_id"]] = per_class.get(row["class_id"], 0) + 1
        for class_id, count in per_class.items():
            conn.execute(
                "UPDATE classes SET room_left = room_left + %s WHERE id = %s", (count, class_id)
            )
    if released:
        log.info("released %s unpaid holds", len(released))


def close_past_classes(conn) -> None:
    """A scheduled class that ended an hour ago is completed, so its instructor is paid for it."""
    closed = conn.execute(
        "UPDATE classes SET status = 'completed', completed_at = now()"
        " WHERE status = 'scheduled'"
        " AND starts_at + make_interval(mins => minutes) < now() - interval '1 hour'"
    ).rowcount
    if closed:
        log.info("completed %s classes", closed)


def purge_old_resets(conn) -> None:
    """Reset links a week past their end are of no use to anyone."""
    conn.execute("DELETE FROM password_resets WHERE expires_at < now() - interval '7 days'")


def purge_old_sign_in_failures(conn) -> None:
    conn.execute("DELETE FROM sign_in_failures WHERE at < now() - interval '1 day'")


def purge_old_webhook_events(conn) -> None:
    conn.execute("DELETE FROM webhook_events WHERE received_at < now() - interval '90 days'")


def purge_sent_outbox(conn) -> None:
    conn.execute("DELETE FROM outbox WHERE sent_at < now() - interval '30 days'")


# ── The waiting list ───────────────────────────────────────────────────────────────────────


def promote_waitlist(conn) -> None:
    """When a place opens in a class, the first member waiting for it is told."""
    open_places = conn.execute(
        "SELECT c.id, c.title, c.starts_at, s.name AS studio FROM classes c"
        " JOIN studios s ON s.id = c.studio_id"
        " WHERE c.status = 'scheduled' AND c.room_left > 0"
        " AND c.starts_at > now() + make_interval(hours => %s)"
        " AND EXISTS (SELECT 1 FROM waitlist w WHERE w.class_id = c.id AND w.offered_at IS NULL)",
        (OFFER_HOURS_BEFORE,),
    ).fetchall()
    # One offer per member waiting: the offer is marked in the same statement that picks it.
    with conn.transaction():
        first_waiting = conn.execute(
            "UPDATE waitlist w SET offered_at = now() FROM (SELECT DISTINCT ON (class_id) id"
            " FROM waitlist WHERE class_id = ANY(%s) AND offered_at IS NULL"
            " ORDER BY class_id, created_at) f, members m"
            " WHERE w.id = f.id AND m.id = w.member_id RETURNING w.class_id, m.email, m.name",
            ([c["id"] for c in open_places],),
        ).fetchall()
        lessons = {c["id"]: c for c in open_places}
        for first in first_waiting:
            lesson = lessons[first["class_id"]]
            when = lesson["starts_at"].strftime("%A %H:%M")
            outbox.email(
                conn,
                first["email"],
                f"A place opened in {lesson['title']}",
                f"Hi {first['name']}, a place opened in {lesson['title']} on {when} at"
                f" {lesson['studio']}. Book it at {settings.public_url}/classes/{lesson['id']}.",
            )


def drop_past_waitlist(conn) -> None:
    conn.execute(
        "DELETE FROM waitlist w USING classes c"
        " WHERE c.id = w.class_id AND c.starts_at < now()"
    )


# ── Refunds ────────────────────────────────────────────────────────────────────────────────


def finish_requested_refunds(conn) -> None:
    """A refund asked for but not answered (the process stopped, Paylane was down) is asked for
    again with the same key, so Paylane pays it at most once."""
    waiting = conn.execute(
        "SELECT id, member_id, amount_cents, credits, paylane_charge_id FROM purchases"
        " WHERE status = 'refund_requested' AND updated_at < now() - interval '10 minutes'"
        " ORDER BY id LIMIT 50"
    ).fetchall()
    for purchase in waiting:
        try:
            refund = paylane.refund(
                purchase["paylane_charge_id"],
                purchase["amount_cents"],
                key=f"refund-purchase-{purchase['id']}",
            )
        except paylane.PaylaneError as exc:
            if exc.status < 500:
                # An answer that will not change: the team looks at it, the job does not ask again.
                conn.execute(
                    "UPDATE purchases SET status = 'refund_failed', updated_at = now()"
                    " WHERE id = %s AND status = 'refund_requested'",
                    (purchase["id"],),
                )
                log.error("refund of purchase %s refused: %s", purchase["id"], exc)
            else:
                log.warning("refund of purchase %s still open: %s", purchase["id"], exc)
            continue
        with conn.transaction():
            done = conn.execute(
                "UPDATE purchases SET status = 'refunded', refunded_at = now()"
                " WHERE id = %s AND status = 'refund_requested'",
                (purchase["id"],),
            ).rowcount
            if done:
                conn.execute(
                    "INSERT INTO refunds (purchase_id, amount_cents, paylane_refund_id)"
                    " VALUES (%s, %s, %s)",
                    (purchase["id"], purchase["amount_cents"], refund["id"]),
                )
                conn.execute(
                    "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
                    (purchase["member_id"], -purchase["credits"],
                     f"refund of purchase {purchase['id']}"),
                )


def finish_pending_purchases(conn) -> None:
    """A pack purchase whose charge answer was lost is settled from Paylane, by its key."""
    pending = conn.execute(
        "SELECT p.id, p.member_id, p.amount_cents, p.charge_key, m.paylane_customer, k.name"
        " FROM purchases p JOIN members m ON m.id = p.member_id JOIN packs k ON k.id = p.pack_id"
        " WHERE p.status = 'pending' AND p.created_at < now() - interval '10 minutes'"
        " ORDER BY p.id LIMIT 50"
    ).fetchall()
    for purchase in pending:
        try:
            charge = paylane.charge(
                customer=purchase["paylane_customer"],
                amount_cents=purchase["amount_cents"],
                description=f"{purchase['name']} class pack",
                key=purchase["charge_key"],
            )
        except paylane.PaylaneError as exc:
            if exc.status < 500:
                # Declined or refused: nothing was charged, and asking again changes nothing.
                conn.execute(
                    "UPDATE purchases SET status = 'failed', updated_at = now()"
                    " WHERE id = %s AND status = 'pending'",
                    (purchase["id"],),
                )
            log.warning("purchase %s not settled: %s", purchase["id"], exc)
            continue
        billing.settle_purchase(conn, purchase["id"], charge["id"])


# ── Calendars ──────────────────────────────────────────────────────────────────────────────


def sync_calendar(conn) -> None:
    """Classes changed since their last publication are published again."""
    stale = conn.execute(
        "SELECT c.id, c.title, c.starts_at, c.minutes, c.calendar_event_id, s.name AS studio_name"
        " FROM classes c JOIN studios s ON s.id = c.studio_id"
        " WHERE c.status = 'scheduled' AND NOT c.calendar_synced ORDER BY c.id LIMIT %s",
        (CALENDAR_BATCH,),
    ).fetchall()
    for lesson in stale:
        try:
            if lesson["calendar_event_id"]:
                calendar.remove(lesson["calendar_event_id"])
            event_id = calendar.publish(lesson)
        except requests.RequestException as exc:
            log.warning("class %s not published yet: %s", lesson["id"], exc)
            continue
        conn.execute(
            "UPDATE classes SET calendar_event_id = %s, calendar_synced = true WHERE id = %s",
            (event_id, lesson["id"]),
        )


def refresh_closure_days(conn) -> None:
    """Each studio keeps a feed of the days it is closed; classes are not offered on them."""
    studios = conn.execute(
        "SELECT id, name, calendar_feed_url FROM studios WHERE calendar_feed_url IS NOT NULL"
    ).fetchall()
    for studio in studios:
        res = session.get(studio["calendar_feed_url"], params={"days": FEED_DAYS}, timeout=FEED_SECONDS)
        if not res.ok:
            log.warning("closure feed of %s answered %s", studio["name"], res.status_code)
            continue
        days = sorted({date.fromisoformat(d["date"]) for d in res.json().get("closed", [])})
        with conn.transaction():
            conn.execute(
                "DELETE FROM closure_days WHERE studio_id = %s AND day >= current_date",
                (studio["id"],),
            )
            for day in days:
                conn.execute(
                    "INSERT INTO closure_days (studio_id, day) VALUES (%s, %s)"
                    " ON CONFLICT DO NOTHING",
                    (studio["id"], day),
                )


def check_paylane_status(conn) -> None:
    """Paylane's own status page, so the team sees an outage before members write in."""
    res = session.get(f"{settings.paylane_url}/status", timeout=10)
    if res.ok and res.json().get("status") != "operational":
        log.warning("Paylane reports %s", res.json().get("status"))


# ── Memberships ────────────────────────────────────────────────────────────────────────────


def end_past_due_memberships(conn) -> None:
    """A membership whose card failed and stayed failed for two weeks ends."""
    with conn.transaction():
        ended = conn.execute(
            "UPDATE memberships s SET status = 'cancelled', ended_at = now() FROM members m"
            " WHERE m.id = s.member_id AND s.status = 'past_due'"
            " AND s.renews_on < current_date - make_interval(days => %s)"
            " RETURNING m.email, m.name",
            (PAST_DUE_DAYS,),
        ).fetchall()
        for member in ended:
            outbox.email(
                conn,
                member["email"],
                "Your Acme Studio membership has ended",
                f"Hi {member['name']}, we could not charge your card for two weeks, so your"
                f" membership has ended. You can start a new one at {settings.public_url}/plans.",
            )


def warn_expiring_cards(conn) -> None:
    """A month before a card on file runs out, its member is asked for a new one."""
    soon = date.today().replace(day=1) + timedelta(days=32)
    members = conn.execute(
        "SELECT m.id, m.email, m.name FROM members m JOIN memberships s ON s.member_id = m.id"
        " WHERE s.status = 'active' AND m.card_expires_on = %s AND m.card_warned_on IS NULL",
        (soon.replace(day=1),),
    ).fetchall()
    for member in members:
        with conn.transaction():
            warned = conn.execute(
                "UPDATE members SET card_warned_on = current_date"
                " WHERE id = %s AND card_warned_on IS NULL",
                (member["id"],),
            ).rowcount
            if warned:
                outbox.email(
                    conn,
                    member["email"],
                    "Your card runs out soon",
                    f"Hi {member['name']}, the card on your account runs out at the end of next"
                    f" month. Add a new one at {settings.public_url}/account.",
                )


# ── Members who stopped coming ─────────────────────────────────────────────────────────────


def ask_lapsed_members_back(conn) -> None:
    """A member with no class for 45 days is asked back once, with one free credit."""
    with conn.transaction():
        lapsed = conn.execute(
            "UPDATE members m SET asked_back_at = now(), credits = credits + 1"
            " WHERE m.archived_at IS NULL AND m.asked_back_at IS NULL"
            " AND m.created_at < now() - interval '45 days'"
            " AND NOT EXISTS (SELECT 1 FROM bookings b JOIN classes c ON c.id = b.class_id"
            " WHERE b.member_id = m.id AND c.starts_at > now() - interval '45 days')"
            " RETURNING m.id, m.email, m.name"
        ).fetchall()
        for member in lapsed:
            conn.execute(
                "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, 1, 'asked back')",
                (member["id"],),
            )
            outbox.email(
                conn,
                member["email"],
                "We kept a place for you",
                f"Hi {member['name']}, it has been a while. There is a free class credit in your"
                f" account: book any class at {settings.public_url}/classes.",
            )


def mail_the_week_to_the_team(conn) -> None:
    """Monday morning: last week's classes, places and money, to the team's inbox, once a week."""
    first = conn.execute(
        "INSERT INTO team_mails (week) VALUES (date_trunc('week', now()) - interval '1 week')"
        " ON CONFLICT DO NOTHING RETURNING week"
    ).fetchone()
    if first is None:
        return
    week = conn.execute(
        "SELECT count(*) FILTER (WHERE c.status = 'completed') AS classes,"
        " count(b.id) FILTER (WHERE b.status = 'paid') AS places,"
        " count(*) FILTER (WHERE c.status = 'cancelled') AS cancelled"
        " FROM classes c LEFT JOIN bookings b ON b.class_id = c.id"
        " WHERE c.starts_at >= date_trunc('week', now()) - interval '1 week'"
        " AND c.starts_at < date_trunc('week', now())"
    ).fetchone()
    money = conn.execute(
        "SELECT coalesce(sum(amount_cents), 0) AS cents FROM purchases"
        " WHERE status = 'paid' AND created_at >= date_trunc('week', now()) - interval '1 week'"
        " AND created_at < date_trunc('week', now())"
    ).fetchone()
    outbox.email(
        conn,
        "team@acme-studio.example",
        "Last week at Acme Studio",
        f"Classes held: {week['classes']}. Places filled: {week['places']}."
        f" Classes cancelled: {week['cancelled']}. Packs sold: {money['cents'] / 100:.2f} EUR.",
    )


# ── Numbers ────────────────────────────────────────────────────────────────────────────────


def rebuild_instructor_stats(conn) -> None:
    """The numbers on each instructor's page: classes taught and places filled, last 90 days."""
    conn.execute(
        "INSERT INTO instructor_stats (instructor_id, taught, filled, updated_at)"
        " SELECT i.id, count(DISTINCT c.id), count(b.id) FILTER (WHERE b.status = 'paid'), now()"
        " FROM instructors i LEFT JOIN classes c ON c.instructor_id = i.id"
        " AND c.status = 'completed' AND c.starts_at > now() - interval '90 days'"
        " LEFT JOIN bookings b ON b.class_id = c.id GROUP BY i.id"
        " ON CONFLICT (instructor_id) DO UPDATE"
        " SET taught = excluded.taught, filled = excluded.filled, updated_at = now()"
    )


def refresh_class_popularity(conn) -> None:
    conn.execute("REFRESH MATERIALIZED VIEW CONCURRENTLY class_popularity")


# ── The nightly copy of the bookings ───────────────────────────────────────────────────────


def _bookings_csv(conn, day: date) -> bytes:
    rows = conn.execute(
        "SELECT b.id, b.member_id, b.class_id, b.status, b.paid_with, b.created_at, b.updated_at"
        " FROM bookings b WHERE b.updated_at >= %s AND b.updated_at < %s ORDER BY b.id",
        (day, day + timedelta(days=1)),
    ).fetchall()
    out = io.StringIO()
    writer = csv.writer(out)
    writer.writerow(["id", "member", "class", "status", "paid_with", "created", "updated"])
    for row in rows:
        writer.writerow(
            [row["id"], row["member_id"], row["class_id"], row["status"], row["paid_with"] or "",
             row["created_at"].isoformat(), row["updated_at"].isoformat()]
        )
    return out.getvalue().encode()


def copy_bookings_offsite(conn) -> None:
    """Yesterday's changed bookings, as a CSV file in the storage bucket."""
    day = datetime.now(UTC).date() - timedelta(days=1)
    body = _bookings_csv(conn, day)
    url = f"https://{settings.backup_bucket}.storage.example/bookings/{day.isoformat()}.csv"
    for attempt in range(1, COPY_TRIES + 1):
        res = session.put(url, data=body, headers={"Content-Type": "text/csv"}, timeout=60)
        if res.ok:
            break
        if attempt == COPY_TRIES:
            # The job stops here and the error service is told; tomorrow's run copies anew.
            res.raise_for_status()
        log.warning("copy of %s not stored (%s), again in a minute", day, res.status_code)
        time.sleep(60)
    log.info("bookings of %s copied (%s bytes)", day, len(body))


SCHEDULE = [
    ("release_unpaid_holds", release_unpaid_holds, IntervalTrigger(minutes=1)),
    ("close_past_classes", close_past_classes, IntervalTrigger(minutes=15)),
    ("promote_waitlist", promote_waitlist, IntervalTrigger(minutes=10)),
    ("drop_past_waitlist", drop_past_waitlist, CronTrigger(hour=2, minute=40)),
    ("finish_requested_refunds", finish_requested_refunds, IntervalTrigger(minutes=10)),
    ("sync_calendar", sync_calendar, IntervalTrigger(minutes=5)),
    ("refresh_closure_days", refresh_closure_days, CronTrigger(hour=1, minute=15)),
    ("check_paylane_status", check_paylane_status, IntervalTrigger(minutes=5)),
    ("end_past_due_memberships", end_past_due_memberships, CronTrigger(hour=7, minute=30)),
    ("warn_expiring_cards", warn_expiring_cards, CronTrigger(day=1, hour=10, minute=0)),
    ("rebuild_instructor_stats", rebuild_instructor_stats, CronTrigger(hour=3, minute=0)),
    ("refresh_class_popularity", refresh_class_popularity, CronTrigger(minute=30)),
    ("purge_old_resets", purge_old_resets, CronTrigger(hour=4, minute=0)),
    ("purge_old_webhook_events", purge_old_webhook_events, CronTrigger(hour=4, minute=10)),
    ("purge_old_sign_in_failures", purge_old_sign_in_failures, CronTrigger(hour=4, minute=15)),
    ("finish_pending_purchases", finish_pending_purchases, IntervalTrigger(minutes=10)),
    ("purge_sent_outbox", purge_sent_outbox, CronTrigger(hour=4, minute=20)),
    ("copy_bookings_offsite", copy_bookings_offsite, CronTrigger(hour=2, minute=5)),
    ("ask_lapsed_members_back", ask_lapsed_members_back, CronTrigger(hour=11, minute=0)),
    ("mail_the_week_to_the_team", mail_the_week_to_the_team, CronTrigger(day_of_week="mon", hour=7, minute=0)),
]
