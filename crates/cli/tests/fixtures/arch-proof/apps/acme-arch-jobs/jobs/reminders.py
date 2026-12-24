"""A heads-up to each member the day before their class, by email or text."""

from app.services import outbox


def run(conn) -> None:
    # Each booking gets one heads-up: the window moves forward with the clock on every run.
    upcoming = conn.execute(
        "SELECT b.id, m.email, m.phone, m.reminders_by_text, m.name, c.title, c.starts_at,"
        " s.name AS studio FROM bookings b JOIN members m ON m.id = b.member_id"
        " JOIN classes c ON c.id = b.class_id JOIN studios s ON s.id = c.studio_id"
        " WHERE b.status = 'paid' AND c.status = 'scheduled'"
        " AND c.starts_at BETWEEN now() + interval '23 hours' AND now() + interval '25 hours'"
    ).fetchall()
    for row in upcoming:
        when = row["starts_at"].strftime("%A %H:%M")
        text = f"Hi {row['name']}, see you at {row['title']} on {when} at {row['studio']}."
        if row["reminders_by_text"] and row["phone"]:
            outbox.enqueue(conn, "sms", {"to": row["phone"], "text": text})
        else:
            outbox.email(conn, row["email"], f"Tomorrow: {row['title']}", text)
