"""Class credits: one credit books one class."""

from datetime import date


def grant(conn, member_id: int, count: int, reason: str, period: date) -> bool:
    """Gives the credits of one period once: a second grant for the same period does nothing."""
    with conn.transaction():
        first = conn.execute(
            "INSERT INTO credit_grants (member_id, period) VALUES (%s, %s)"
            " ON CONFLICT DO NOTHING RETURNING member_id",
            (member_id, period),
        ).fetchone()
        if first is None:
            return False
        conn.execute(
            "UPDATE members SET credits = credits + %s WHERE id = %s",
            (count, member_id),
        )
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
            (member_id, count, reason),
        )
    return True


def transfer(conn, from_id: int, to_id: int, count: int) -> bool:
    # Both members' credits and the log change together or not at all.
    with conn.transaction():
        taken = conn.execute(
            "UPDATE members SET credits = credits - %s WHERE id = %s AND credits >= %s",
            (count, from_id, count),
        ).rowcount
        if taken == 0:
            return False
        conn.execute("UPDATE members SET credits = credits + %s WHERE id = %s", (count, to_id))
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s), (%s, %s, %s)",
            (from_id, -count, f"gift to {to_id}", to_id, count, f"gift from {from_id}"),
        )
    return True
