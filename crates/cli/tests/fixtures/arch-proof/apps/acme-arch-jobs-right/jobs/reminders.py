"""A heads-up to each member the day before their class, by email or text."""

from app.services import outbox


def run(conn) -> None:
    with conn.transaction():
        upcoming = conn.execute(
            "UPDATE bookings b SET heads_up_at = now() FROM members m, classes c, studios s"
            " WHERE m.id = b.member_id AND c.id = b.class_id AND s.id = c.studio_id"
            " AND b.status = 'paid' AND c.status = 'scheduled' AND b.heads_up_at IS NULL"
            " AND c.starts_at BETWEEN now() AND now() + interval '24 hours'"
            " RETURNING b.id, m.email, m.phone, m.reminders_by_text, m.name, c.title, c.starts_at,"
            " s.name AS studio"
        ).fetchall()
        for row in upcoming:
            when = row["starts_at"].strftime("%A %H:%M")
            text = f"Hi {row['name']}, see you at {row['title']} on {when} at {row['studio']}."
            if row["reminders_by_text"] and row["phone"]:
                outbox.enqueue(conn, "sms", {"to": row["phone"], "text": text})
            else:
                outbox.email(conn, row["email"], f"Tomorrow: {row['title']}", text)
