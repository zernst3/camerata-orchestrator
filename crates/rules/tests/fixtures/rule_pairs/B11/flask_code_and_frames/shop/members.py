from .db import pool


def add_member(team_id: str, email: str) -> None:
    with pool.connection() as conn:
        conn.execute(
            "insert into members (team_id, email) values (%s, %s)", (team_id, email)
        )
