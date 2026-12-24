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


def use_reset(conn, token: str) -> int | None:
    """The member of a reset link still valid, marking it used in the same statement, so a link
    works once even when it is sent twice at the same moment."""
    row = conn.execute(
        "UPDATE password_resets SET used_at = now()"
        " WHERE token_hash = %s AND used_at IS NULL AND expires_at > now() RETURNING member_id",
        (_hash(token),),
    ).fetchone()
    return row["member_id"] if row else None
