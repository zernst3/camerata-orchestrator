# Acme Club

The booking system of a sports club: courses, courts, a club shop account for each member and the
office's own pages.

- `apps/web`: the site for members and for the office (React, Vite)
- `services/api`: the server (Express, Postgres)
- `services/worker`: mails, reminders and the nightly jobs
- `packages`: code that the server and the worker share
- `db/migrations`: the database, run in order by `npm run migrate`
- `deploy`: how the live system is started

The live system is one machine: one `api` container, one `worker` container and the proxy in front,
all in `docker-compose.yml`.

## Run it on your computer

```bash
npm install
npm run migrate
npm run dev
```
