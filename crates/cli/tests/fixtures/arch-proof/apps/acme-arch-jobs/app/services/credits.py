"""Class credits: one credit books one class."""


def grant(conn, member_id: int, count: int, reason: str) -> None:
    with conn.transaction():
        conn.execute(
            "UPDATE members SET credits = credits + %s WHERE id = %s",
            (count, member_id),
        )
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
            (member_id, count, reason),
        )


def transfer(conn, from_id: int, to_id: int, count: int) -> bool:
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
