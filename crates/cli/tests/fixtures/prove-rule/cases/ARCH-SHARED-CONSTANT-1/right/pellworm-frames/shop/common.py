"""What the parts of the shop share: the database, Redis and who is signed in."""

import os
from collections.abc import Iterator
from decimal import Decimal
from uuid import UUID

from fastapi import Depends, Header, HTTPException, status
from psycopg import Connection
from psycopg_pool import ConnectionPool
from redis import Redis

DATABASE_URL = os.environ["DATABASE_URL"]
SAW_URL = os.environ["SAW_URL"].rstrip("/")

CENT = Decimal("0.01")

# Opened when the API starts. The worker makes a connection of its own for each job.
pool = ConnectionPool(
    DATABASE_URL, min_size=1, max_size=10, open=False, kwargs={"autocommit": True}
)
redis = Redis.from_url(os.environ["REDIS_URL"])


def connection() -> Iterator[Connection]:
    with pool.connection() as conn:
        yield conn


def _session(authorization: str, conn: Connection) -> tuple[UUID, bool]:
    scheme, _, token = authorization.partition(" ")
    row = None
    if scheme.lower() == "bearer" and token:
        row = conn.execute(
            "SELECT s.customer_id, c.shop_staff FROM sessions s JOIN customers c"
            " ON c.id = s.customer_id"
            " WHERE s.token_hash = encode(sha256(%s::bytea), 'hex') AND s.expires_at > now()",
            (token.encode(),),
        ).fetchone()
    if row is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return row


def signed_in_customer(
    authorization: str = Header(default=""), conn: Connection = Depends(connection)
) -> UUID:
    return _session(authorization, conn)[0]


def shop_staff(
    authorization: str = Header(default=""), conn: Connection = Depends(connection)
) -> None:
    if not _session(authorization, conn)[1]:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "Only for the shop's staff")
