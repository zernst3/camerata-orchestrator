import { createHash, randomBytes, timingSafeEqual } from "node:crypto";

import argon2 from "argon2";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

/** The accounts of the cinema. The box office and the film club are sites of their own. */
const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    ACCOUNTS_ORIGIN: z.url(),
    BOX_OFFICE_ORIGIN: z.url(),
    FILM_CLUB_ORIGIN: z.url(),
    SITES_KEY: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const accounts = new URL(settings.ACCOUNTS_ORIGIN).origin;
const sites = new Set(
  [settings.BOX_OFFICE_ORIGIN, settings.FILM_CLUB_ORIGIN].map((site) => new URL(site).origin),
);
const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  statement_timeout: 5_000,
});
pool.on("error", (error) => console.error("database connection lost", error.name));

const app = express();
app.set("trust proxy", 1);
app.use(express.urlencoded({ extended: false, limit: "20kb" }));
app.use(express.json({ limit: "20kb" }));

const sha256 = (text: string) => createHash("sha256").update(text).digest();

/** Browsers name the site a form was sent from; only the pages of the accounts may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== accounts) {
    res.status(403).send("This form was sent from another site.");
    return;
  }
  next();
}

/** The servers of the two sites know this key, and no browser does. */
function sitesOnly(req: Request, res: Response, next: NextFunction) {
  const [scheme, key] = (req.get("authorization") ?? "").split(" ");
  if (scheme !== "Bearer" || !key || !timingSafeEqual(sha256(key), sha256(settings.SITES_KEY))) {
    res.status(401).json({ problem: "key" });
    return;
  }
  next();
}

const signInLimit = rateLimit({ windowMs: 15 * 60_000, limit: 20, standardHeaders: "draft-8" });
const unknownGuestHash = await argon2.hash(randomBytes(16).toString("hex"));

const signInForm = z.object({
  email: z.string().trim().toLowerCase().pipe(z.email().max(254)),
  password: z.string().min(1).max(200),
  goto: z.url().max(500).default(settings.BOX_OFFICE_ORIGIN),
});

/** One ticket lets one site start its own session for the guest. It works once, for a minute. */
async function newTicket(guestId: string): Promise<string> {
  const ticket = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO tickets (ticket_hash, guest_id, expires_at)
     VALUES ($1, $2, now() + interval '1 minute')`,
    [sha256(ticket).toString("hex"), guestId],
  );
  return ticket;
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.post("/sign-in", ownPagesOnly, signInLimit, async (req, res) => {
  const form = signInForm.safeParse(req.body);
  if (!form.success) {
    res.redirect(303, "/sign-in?problem=form");
    return;
  }
  const found = await pool.query<{ id: string; password_hash: string }>(
    "SELECT id, password_hash FROM guests WHERE email = $1",
    [form.data.email],
  );
  const guest = found.rows[0];
  const matches = await argon2.verify(guest?.password_hash ?? unknownGuestHash, form.data.password);
  if (!guest || !matches) {
    res.redirect(303, "/sign-in?problem=credentials");
    return;
  }
  const asked = new URL(form.data.goto);
  const target = sites.has(asked.origin) ? asked : new URL(settings.BOX_OFFICE_ORIGIN);
  target.searchParams.set("ticket", await newTicket(guest.id));
  res.redirect(303, target.href);
});

/** A site's server trades the ticket for the guest it belongs to. */
app.post("/tickets/redeem", sitesOnly, async (req, res) => {
  const body = z.object({ ticket: z.string().min(1).max(100) }).safeParse(req.body);
  if (!body.success) {
    res.status(400).json({ problem: "ticket" });
    return;
  }
  const used = await pool.query<{ id: string; display_name: string }>(
    `WITH used AS (
       DELETE FROM tickets WHERE ticket_hash = $1 RETURNING guest_id, expires_at
     )
     SELECT g.id, g.display_name FROM used JOIN guests g ON g.id = used.guest_id
      WHERE used.expires_at > now()`,
    [sha256(body.data.ticket).toString("hex")],
  );
  const guest = used.rows[0];
  if (!guest) {
    res.status(404).json({ problem: "ticket" });
    return;
  }
  res.json({ id: guest.id, displayName: guest.display_name });
});

const newsForm = z.object({
  email: z.string().trim().toLowerCase().pipe(z.email().max(254)),
  back: z.url().max(500).default(settings.FILM_CLUB_ORIGIN),
});
const newsLimit = rateLimit({ windowMs: 60 * 60_000, limit: 10, standardHeaders: "draft-8" });

/** The programme by email, from the form that stands on the accounts pages. */
app.post("/programme", ownPagesOnly, newsLimit, async (req, res) => {
  const form = newsForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).send("Please enter your email address.");
    return;
  }
  await pool.query(
    "INSERT INTO programme_requests (email) VALUES ($1) ON CONFLICT (email) DO NOTHING",
    [form.data.email],
  );
  const back = new URL(form.data.back);
  res.redirect(303, sites.has(back.origin) ? back.href : settings.FILM_CLUB_ORIGIN);
});

app.use((error: unknown, _req: Request, res: Response, _next: NextFunction) => {
  console.error("accounts request failed", error instanceof Error ? error.name : "unknown");
  res.status(500).send("Something went wrong. Please try again.");
});

const server = app.listen(settings.PORT);

process.once("SIGTERM", () => {
  server.close(() => void pool.end());
});
