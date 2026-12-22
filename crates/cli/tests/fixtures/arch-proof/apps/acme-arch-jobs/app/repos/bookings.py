"""Reading and writing bookings."""


def get(conn, booking_id: int) -> dict | None:
    return conn.execute(
        "SELECT id, member_id, class_id, status, paid_with FROM bookings WHERE id = %s",
        (booking_id,),
    ).fetchone()


def for_member(conn, member_id: int) -> list[dict]:
    return conn.execute(
        "SELECT b.id, b.status, b.hold_until, c.id AS class_id, c.title, c.starts_at, s.name AS studio"
        " FROM bookings b JOIN classes c ON c.id = b.class_id JOIN studios s ON s.id = c.studio_id"
        " WHERE b.member_id = %s AND c.starts_at > now() - interval '30 days'"
        " ORDER BY c.starts_at",
        (member_id,),
    ).fetchall()


def set_status(conn, booking_id: int, status: str) -> None:
    conn.execute(
        "UPDATE bookings SET status = %s, updated_at = now() WHERE id = %s",
        (status, booking_id),
    )
