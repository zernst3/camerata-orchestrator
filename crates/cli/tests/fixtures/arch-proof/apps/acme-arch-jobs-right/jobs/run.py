"""Runs one job by hand, for example after a deploy that stopped it: python -m jobs.run credits."""

import logging
import sys

import sentry_sdk

from app.config import settings
from app.db import pool
from jobs import credits, maintenance, payouts, reminders, renewals, worker
from jobs.runner import run_job

JOBS = {
    "outbox": worker.run,
    "renewals": renewals.run,
    "reminders": reminders.run,
    "credits": credits.run,
    "payouts": payouts.run,
    **{name: job for name, job, _ in maintenance.SCHEDULE},
}


def main(argv: list[str]) -> int:
    if len(argv) != 2 or argv[1] not in JOBS:
        print(f"usage: python -m jobs.run [{'|'.join(sorted(JOBS))}]")
        return 2
    logging.basicConfig(level=settings.log_level.upper())
    if settings.sentry_dsn:
        sentry_sdk.init(dsn=settings.sentry_dsn, environment="production")
    pool.open(wait=True)
    run_job(argv[1], JOBS[argv[1]])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
