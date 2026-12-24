# Acme Desk API

The server behind the Acme Desk web app: tickets, customers, invoices and reports.

```bash
npm install
DATABASE_URL=postgres://localhost/acme_desk SESSION_SECRET=dev MAILER_URL=https://mailer.example \
  MAILER_TOKEN=dev WEB_ORIGIN=http://localhost:5173 npm start
```

In production it runs under pm2 with `ecosystem.config.cjs`.
