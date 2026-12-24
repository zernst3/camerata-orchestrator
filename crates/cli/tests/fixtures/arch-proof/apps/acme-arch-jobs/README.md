# Acme Studio

Class bookings for the Acme Studio chain: members book a place in a class, pay with a class
pack or by card, and a worker runs the scheduled jobs (renewals, reminders, credits, payouts and
upkeep).

```bash
pip install -e .
psql "$DATABASE_URL" -f migrations/0001_init.sql
uvicorn app.main:app --reload
python -m jobs.scheduler
```

Settings come from the environment or a `.env` file; see `app/config.py`. In production the
`Procfile` runs the web process and one worker.
