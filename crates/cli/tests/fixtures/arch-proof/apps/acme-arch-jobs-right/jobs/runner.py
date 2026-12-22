"""Runs one job with a connection of its own and notes how it went."""

import logging
import time
from collections.abc import Callable

import sentry_sdk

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
        log.exception("job %s stopped", name)
        sentry_sdk.capture_exception(exc)
        return
    log.info("job %s done in %.1fs", name, time.monotonic() - started)
