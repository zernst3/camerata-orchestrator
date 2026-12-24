"""Reading classes."""


def upcoming(conn, studio_id: int | None, level: str | None, day, limit: int) -> list[dict]:
    return conn.execute(
        "SELECT c.id, c.title, c.level, c.starts_at, c.minutes, c.room_left, c.price_cents,"
        " c.studio_id, s.name AS studio, i.name AS instructor"
        " FROM classes c JOIN studios s ON s.id = c.studio_id JOIN instructors i ON i.id = c.instructor_id"
        " WHERE c.status = 'scheduled' AND c.starts_at > now()"
        " AND (%(studio)s::bigint IS NULL OR c.studio_id = %(studio)s)"
        " AND (%(level)s::text IS NULL OR c.level = %(level)s)"
        " AND (%(day)s::date IS NULL OR (c.starts_at AT TIME ZONE 'UTC')::date = %(day)s)"
        " ORDER BY c.starts_at LIMIT %(limit)s",
        {"studio": studio_id, "level": level, "day": day, "limit": limit},
    ).fetchall()


def get(conn, class_id: int) -> dict | None:
    return conn.execute(
        "SELECT c.id, c.title, c.starts_at, c.minutes, c.room_left, c.price_cents, c.status,"
        " c.calendar_event_id, s.name AS studio_name"
        " FROM classes c JOIN studios s ON s.id = c.studio_id WHERE c.id = %s",
        (class_id,),
    ).fetchone()
