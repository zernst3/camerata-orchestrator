"""Runs one job with a connection of its own and notes how it went."""

import logging
import time
from collections.abc import Callable

from app.db import connection

log = logging.getLogger("jobs")


def run_job(name: str, job: Callable) -> None:
    started = time.monotonic()
    try:
        with connection() as conn:
            # One run of a job at a time, also if a second worker is started by mistake.
            locked = conn.execute("SELECT pg_try_advisory_lock(hashtext(%s)) AS ok", (name,)).fetchone()
            if not locked["ok"]:
                log.info("job %s is already running elsewhere", name)
                return
            try:
                job(conn)
            finally:
                conn.execute("SELECT pg_advisory_unlock(hashtext(%s))", (name,))
    except Exception as exc:  # one job that stops must not stop the scheduler
        print(f"job {name} stopped: {exc!r}")
        return
    log.info("job %s done in %.1fs", name, time.monotonic() - started)
