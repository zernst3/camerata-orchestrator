"""The worker process: runs the jobs on their schedule. The Procfile starts exactly one."""

import logging

import sentry_sdk
from apscheduler.schedulers.blocking import BlockingScheduler

from app.config import settings
from app.db import pool
from jobs import credits, maintenance, payouts, reminders, renewals, worker
from jobs.runner import run_job


def main() -> None:
    logging.basicConfig(level=settings.log_level.upper())
    if settings.sentry_dsn:
        sentry_sdk.init(dsn=settings.sentry_dsn, environment="production")
    pool.open(wait=True)
    sched = BlockingScheduler(
        timezone="UTC",
        job_defaults={"coalesce": True, "max_instances": 1, "misfire_grace_time": 3600},
    )
    sched.add_job(run_job, "interval", seconds=20, args=["outbox", worker.run], id="outbox")
    sched.add_job(run_job, "cron", hour=6, minute=10, args=["renewals", renewals.run], id="renewals")
    sched.add_job(run_job, "cron", minute=5, args=["reminders", reminders.run], id="reminders")
    sched.add_job(run_job, "cron", day=1, hour=4, minute=20, args=["credits", credits.run], id="credits")
    sched.add_job(run_job, "cron", day=2, hour=9, minute=0, args=["payouts", payouts.run], id="payouts")
    for name, job, trigger in maintenance.SCHEDULE:
        sched.add_job(run_job, trigger, args=[name, job], id=name)
    sched.start()


if __name__ == "__main__":
    main()
