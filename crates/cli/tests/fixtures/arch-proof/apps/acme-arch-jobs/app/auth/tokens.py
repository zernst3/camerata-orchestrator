"""Password reset links: only the hash of each token is kept."""

import hashlib
import secrets
from datetime import UTC, datetime, timedelta

RESET_MINUTES = 30


def _hash(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


def create_reset(conn, member_id: int) -> str:
    token = secrets.token_urlsafe(32)
    conn.execute(
        "INSERT INTO password_resets (member_id, token_hash, expires_at) VALUES (%s, %s, %s)",
        (member_id, _hash(token), datetime.now(UTC) + timedelta(minutes=RESET_MINUTES)),
    )
    return token


def find_reset(conn, token: str) -> dict | None:
    return conn.execute(
        "SELECT id, member_id FROM password_resets"
        " WHERE token_hash = %s AND used_at IS NULL AND expires_at > now()",
        (_hash(token),),
    ).fetchone()


def mark_used(conn, reset_id: int) -> None:
    conn.execute("UPDATE password_resets SET used_at = now() WHERE id = %s", (reset_id,))
