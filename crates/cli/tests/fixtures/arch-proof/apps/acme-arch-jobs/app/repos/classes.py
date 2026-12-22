"""Reading classes."""


def upcoming(conn) -> list[dict]:
    return conn.execute(
        "SELECT c.id, c.title, c.level, c.starts_at, c.minutes, c.room_left, c.price_cents,"
        " c.studio_id, s.name AS studio, i.name AS instructor"
        " FROM classes c JOIN studios s ON s.id = c.studio_id JOIN instructors i ON i.id = c.instructor_id"
        " WHERE c.status = 'scheduled' AND c.starts_at > now()"
        " ORDER BY c.starts_at"
    ).fetchall()


def get(conn, class_id: int) -> dict | None:
    return conn.execute(
        "SELECT c.id, c.title, c.starts_at, c.minutes, c.room_left, c.price_cents, c.status,"
        " c.calendar_event_id, s.name AS studio_name"
        " FROM classes c JOIN studios s ON s.id = c.studio_id WHERE c.id = %s",
        (class_id,),
    ).fetchone()
