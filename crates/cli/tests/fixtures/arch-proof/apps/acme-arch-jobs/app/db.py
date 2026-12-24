"""Database access: one connection pool for each process."""

from collections.abc import Iterator
from contextlib import contextmanager

import psycopg
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool

from app.config import settings

pool = ConnectionPool(
    settings.database_url,
    min_size=1,
    max_size=settings.db_pool_size,
    kwargs={"autocommit": True, "row_factory": dict_row},
    open=False,
)

replica_pool = ConnectionPool(
    settings.replica_url,
    min_size=1,
    max_size=4,
    kwargs={"autocommit": True, "row_factory": dict_row},
    open=False,
)


@contextmanager
def connection() -> Iterator[psycopg.Connection]:
    with pool.connection() as conn:
        yield conn


@contextmanager
def replica() -> Iterator[psycopg.Connection]:
    with replica_pool.connection() as conn:
        yield conn
