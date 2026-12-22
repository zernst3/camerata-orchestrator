import cookieParser from "cookie-parser";
import cors from "cors";
import express from "express";
import { config } from "./config.js";
import { requireRole, requireUser } from "./auth.js";
import sessionRouter from "./routes/session.js";
import usersRouter from "./routes/users.js";
import ticketsRouter from "./routes/tickets.js";
import customersRouter from "./routes/customers.js";
import invoicesRouter from "./routes/invoices.js";
import reportsRouter from "./routes/reports.js";
import adminRouter from "./routes/admin.js";

const app = express();

app.use(cors({ origin: config.webOrigin, credentials: true }));
app.use(express.json({ limit: "1mb" }));
app.use(cookieParser());
// Every answer of the API is about one signed in account, so no cache may keep it.
app.use("/api", (req, res, next) => {
  res.set("Cache-Control", "no-store");
  next();
});

app.get("/health", (req, res) => res.json({ ok: true }));

app.use("/api/session", sessionRouter);
app.use("/api/users", usersRouter);
app.use("/api/tickets", ticketsRouter);
app.use("/api/customers", customersRouter);
app.use("/api/invoices", invoicesRouter);
app.use("/api/reports", reportsRouter);
app.use("/api/admin", requireUser, requireRole("admin"), adminRouter);

app.use((req, res) => {
  res.status(404).json({ error: "Not found." });
});

app.use((error, req, res, next) => {
  if (res.headersSent) return next(error);
  // A request the body parser refused (bad JSON, too large) is the caller's error, not ours.
  const status = Number(error.status ?? error.statusCode);
  if (status >= 400 && status < 500) {
    const message = status === 413 ? "The request is too large." : "The request could not be read.";
    return res.status(status).json({ error: message });
  }
  console.error(error);
  res.status(500).json({ error: "Something went wrong on our side." });
});

app.listen(config.port, () => {
  console.log(`acme-desk-api listening on ${config.port}`);
});
