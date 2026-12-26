import { createHash, randomBytes } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { pino } from "pino";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    TURNSTILE_SECRET: z.string().min(1),
    SLACK_WEBHOOK_URL: z.url(),
    SEARCH_URL: z.url(),
    SEARCH_KEY: z.string().min(1),
    TRUSTED_PROXY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const log = pino();
const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  statement_timeout: 5_000,
});
pool.on("error", (error) => log.error({ kind: error.name }, "database connection lost"));

const app = express();
app.set("trust proxy", settings.TRUSTED_PROXY);
app.use(helmet());
app.use(express.json({ limit: "20kb" }));

const bookingLimit = rateLimit({ windowMs: 60_000, limit: 10, standardHeaders: "draft-8" });
const workshopId = z.object({ id: z.uuid() });

interface Workshop {
  id: string;
  title: string;
  starts_at: Date;
  places_left: number;
  price_cents: number;
}

/** Asks Cloudflare whether the form was filled in by a person. */
async function filledInByAPerson(token: string): Promise<boolean> {
  const answer = await fetch("https://challenges.cloudflare.com/turnstile/v0/siteverify", {
    method: "POST",
    body: new URLSearchParams({ secret: settings.TURNSTILE_SECRET, response: token }),
    signal: AbortSignal.timeout(5_000),
  });
  if (!answer.ok) {
    throw new Error(`Turnstile answered ${answer.status}`);
  }
  const verdict = (await answer.json()) as { success: boolean };
  return verdict.success;
}

/** Writes a line into the channel that the studio's team reads. */
async function tellTheTeam(text: string): Promise<void> {
  const answer = await fetch(settings.SLACK_WEBHOOK_URL, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ text }),
    signal: AbortSignal.timeout(3_000),
  });
  if (!answer.ok) {
    throw new Error(`Slack answered ${answer.status}`);
  }
}

/** Puts a workshop into the index behind the search box of the website. */
async function putInSearch(workshop: Workshop): Promise<void> {
  const answer = await fetch(`${settings.SEARCH_URL}/indexes/workshops/documents`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${settings.SEARCH_KEY}`,
    },
    body: JSON.stringify([
      { id: workshop.id, title: workshop.title, startsAt: workshop.starts_at.toISOString() },
    ]),
    signal: AbortSignal.timeout(3_000),
  });
  if (!answer.ok) {
    throw new Error(`The search index answered ${answer.status}`);
  }
}

/** Lets a request pass when it carries the session of somebody who works at the studio. */
async function staffOnly(req: Request, res: Response, next: NextFunction) {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const found = await pool.query(
    "SELECT 1 FROM staff_sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(token).digest("hex")],
  );
  if (found.rowCount === 0) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  next();
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/workshops", async (_req, res) => {
  const found = await pool.query<Workshop>(
    `SELECT id, title, starts_at, places_left, price_cents FROM workshops
      WHERE starts_at > now() ORDER BY starts_at LIMIT 60`,
  );
  res.json({ workshops: found.rows });
});

const bookingForm = z.object({
  name: z.string().trim().min(1).max(100),
  email: z.email().max(200).toLowerCase(),
  places: z.number().int().min(1).max(4),
  captcha: z.string().min(1).max(2048),
});

app.post("/workshops/:id/bookings", bookingLimit, async (req, res) => {
  const { id } = workshopId.parse(req.params);
  const form = bookingForm.parse(req.body);
  if (!(await filledInByAPerson(form.captcha))) {
    res.status(403).json({ problem: "captcha" });
    return;
  }

  const code = randomBytes(6).toString("hex").toUpperCase();
  const booked = await pool.query<{ title: string; places_left: number }>(
    `WITH taken AS (
       UPDATE workshops SET places_left = places_left - $2
        WHERE id = $1 AND places_left >= $2 AND starts_at > now()
        RETURNING id, title, places_left
     ), added AS (
       INSERT INTO bookings (workshop_id, code, name, email, places)
       SELECT id, $3, $4, $5, $2 FROM taken
     )
     SELECT title, places_left FROM taken`,
    [id, form.places, code, form.name, form.email],
  );
  const workshop = booked.rows[0];
  if (!workshop) {
    res.status(409).json({ problem: "full" });
    return;
  }

  await tellTheTeam(
    `${form.places} more for "${workshop.title}", ${workshop.places_left} places left`,
  ).catch((error: Error) => log.warn({ workshop: id, reason: error.message }, "team not told"));
  res.status(201).json({ code, title: workshop.title, places: form.places });
});

const workshopForm = z.object({
  title: z.string().trim().min(3).max(120),
  startsAt: z.iso.datetime(),
  places: z.number().int().min(1).max(20),
  priceCents: z.number().int().min(0).max(100_000),
});

app.post("/workshops", staffOnly, async (req, res) => {
  const form = workshopForm.parse(req.body);
  const added = await pool.query<Workshop>(
    `INSERT INTO workshops (title, starts_at, places_left, price_cents)
     VALUES ($1, $2, $3, $4)
     RETURNING id, title, starts_at, places_left, price_cents`,
    [form.title, form.startsAt, form.places, form.priceCents],
  );
  const workshop = added.rows[0]!;
  try {
    await putInSearch(workshop);
  } catch (error) {
    // The nightly run of scripts/reindex picks up what is missing.
    log.warn({ workshop: workshop.id, reason: (error as Error).message }, "not in the search yet");
  }
  res.status(201).json(workshop);
});

app.use((_req, res) => {
  res.status(404).json({ problem: "address" });
});

app.use((error: Error & { status?: number }, _req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
    return;
  }
  // A booking code or a workshop's title is free to repeat, one address per workshop is not.
  if (error instanceof pg.DatabaseError && error.constraint === "bookings_one_per_email") {
    res.status(409).json({ problem: "already-booked" });
    return;
  }
  if (error.status && error.status < 500) {
    res.status(error.status).json({ problem: "request" });
    return;
  }
  log.error({ kind: error.name, reason: error.message }, "request failed");
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT, () => log.info({ port: settings.PORT }, "listening"));

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    server.close(() => void pool.end());
  });
}
