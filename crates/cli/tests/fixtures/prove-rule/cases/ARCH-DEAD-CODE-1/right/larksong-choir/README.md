# Larksong choir

The server behind the choir's app: rehearsals, who is coming and who is not.

- `npm start` runs the server.
- `npm run remind` writes to everybody who has not answered for the next day's rehearsal. The host
  runs it once a day at five in the afternoon.

Both read `DATABASE_URL`. The reminders need `RESEND_API_KEY` as well.
