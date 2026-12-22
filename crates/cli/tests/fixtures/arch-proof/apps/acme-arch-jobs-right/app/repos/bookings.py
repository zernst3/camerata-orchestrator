"""Reading and writing bookings."""


def get_for_member(conn, booking_id: int, member_id: int) -> dict | None:
    return conn.execute(
        "SELECT id, member_id, class_id, status, paid_with FROM bookings"
        " WHERE id = %s AND member_id = %s",
        (booking_id, member_id),
    ).fetchone()


def for_member(conn, member_id: int) -> list[dict]:
    return conn.execute(
        "SELECT b.id, b.status, b.hold_until, c.id AS class_id, c.title, c.starts_at, s.name AS studio"
        " FROM bookings b JOIN classes c ON c.id = b.class_id JOIN studios s ON s.id = c.studio_id"
        " WHERE b.member_id = %s AND c.starts_at > now() - interval '30 days'"
        " ORDER BY c.starts_at",
        (member_id,),
    ).fetchall()


def mark_paid(conn, booking_id: int, charge_id: str) -> bool:
    """A held booking becomes paid. A booking in any other state is left as it is."""
    return (
        conn.execute(
            "UPDATE bookings SET status = 'paid', paid_with = 'card', paylane_charge_id = %s,"
            " updated_at = now() WHERE id = %s AND status = 'held'",
            (charge_id, booking_id),
        ).rowcount
        == 1
    )
