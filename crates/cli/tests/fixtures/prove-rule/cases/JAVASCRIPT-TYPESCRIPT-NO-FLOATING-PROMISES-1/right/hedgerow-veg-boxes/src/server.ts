import { createHash } from "node:crypto";

import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    PACKING_SHED_URL: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  connectionTimeoutMillis: 5_000,
});
pool.on("error", (error) => console.error("idle database connection failed", error));

const appOrigin = new URL(settings.APP_ORIGIN).origin;

const app = express();
app.use(express.json({ limit: "10kb" }));
app.use(cookieParser());

interface Subscriber {
  id: string;
  firstName: string;
  boxId: string;
}

/** The day a box is delivered, always a Thursday. */
const deliveryDay = z.iso.date().refine((day) => new Date(`${day}T00:00:00Z`).getUTCDay() === 4);

const dayBody = z.object({ day: deliveryDay });
const dislikesBody = z.object({ vegetables: z.array(z.string().trim().min(1).max(40)).max(10) });

/** Browsers name the site a request comes from; only the farm's own pages may change a box. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== appOrigin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  next();
}

async function subscriberOf(req: Request): Promise<Subscriber | undefined> {
  const token: unknown = req.cookies["hedgerow_session"];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<Subscriber>(
    `SELECT s.id, s.first_name AS "firstName", b.id AS "boxId"
       FROM sessions t
       JOIN subscribers s ON s.id = t.subscriber_id
       JOIN boxes b ON b.subscriber_id = s.id
      WHERE t.token_hash = $1 AND t.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
}

/** Boxes are packed on Wednesday from six in the morning, UTC. After that nothing changes. */
function isPacked(day: string): boolean {
  const packing = new Date(`${day}T06:00:00Z`);
  packing.setUTCDate(packing.getUTCDate() - 1);
  return Date.now() >= packing.getTime();
}

async function skipDay(boxId: string, day: string): Promise<void> {
  await pool.query(
    `INSERT INTO skipped_deliveries (box_id, delivery_day) VALUES ($1, $2)
     ON CONFLICT (box_id, delivery_day) DO NOTHING`,
    [boxId, day],
  );
}

async function unskipDay(boxId: string, day: string): Promise<void> {
  await pool.query("DELETE FROM skipped_deliveries WHERE box_id = $1 AND delivery_day = $2", [
    boxId,
    day,
  ]);
}

async function setDislikes(boxId: string, vegetables: string[]): Promise<void> {
  await pool.query("UPDATE boxes SET dislikes = $2 WHERE id = $1", [boxId, vegetables]);
}

async function upcomingSkips(boxId: string): Promise<string[]> {
  const found = await pool.query<{ day: string }>(
    `SELECT to_char(delivery_day, 'YYYY-MM-DD') AS day
       FROM skipped_deliveries
      WHERE box_id = $1 AND delivery_day >= current_date
      ORDER BY delivery_day
      LIMIT 52`,
    [boxId],
  );
  return found.rows.map((row) => row.day);
}

/** Refreshes the count on the shed's wall display, which also refreshes by itself every hour. */
async function refreshShedDisplay(day: string): Promise<void> {
  try {
    const response = await fetch(new URL(`/display/${day}/refresh`, settings.PACKING_SHED_URL), {
      method: "POST",
      signal: AbortSignal.timeout(3_000),
    });
    if (!response.ok) {
      console.warn("the shed display was not refreshed", { day, status: response.status });
    }
  } catch (error) {
    console.warn("the shed display is out of reach", { day, error });
  }
}

app.get("/health", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/box", async (req, res) => {
  const subscriber = await subscriberOf(req);
  if (!subscriber) {
    res.status(401).json({ problem: "sign-in" });
    return;
  }
  res.set("Cache-Control", "no-store");
  res.json({ name: subscriber.firstName, skipped: await upcomingSkips(subscriber.boxId) });
});

app.put("/box/dislikes", ownPagesOnly, async (req, res) => {
  const subscriber = await subscriberOf(req);
  if (!subscriber) {
    res.status(401).json({ problem: "sign-in" });
    return;
  }
  const body = dislikesBody.safeParse(req.body);
  if (!body.success) {
    res.status(400).json({ problem: "vegetables" });
    return;
  }
  await setDislikes(subscriber.boxId, body.data.vegetables);
  res.json({ saved: true });
});

app.post("/box/skips", ownPagesOnly, async (req, res) => {
  const subscriber = await subscriberOf(req);
  if (!subscriber) {
    res.status(401).json({ problem: "sign-in" });
    return;
  }
  const body = dayBody.safeParse(req.body);
  if (!body.success || isPacked(body.data.day)) {
    res.status(409).json({ problem: "too-late-or-no-delivery-day" });
    return;
  }
  await skipDay(subscriber.boxId, body.data.day);
  res.status(201).json({ saved: true, day: body.data.day });
});

app.delete("/box/skips/:day", ownPagesOnly, async (req, res) => {
  const subscriber = await subscriberOf(req);
  if (!subscriber) {
    res.status(401).json({ problem: "sign-in" });
    return;
  }
  const day = deliveryDay.safeParse(req.params.day);
  if (!day.success || isPacked(day.data)) {
    res.status(409).json({ problem: "too-late-or-no-delivery-day" });
    return;
  }
  await unskipDay(subscriber.boxId, day.data);
  void refreshShedDisplay(day.data);
  res.json({ saved: true, day: day.data });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  const status = error instanceof Error && "status" in error ? Number(error.status) : 500;
  if (status >= 400 && status < 500) {
    res.status(status).json({ problem: "unreadable-request" });
    return;
  }
  console.error("request failed", { method: req.method, route: req.route?.path, error });
  res.status(500).json({ problem: "try-again-later" });
});

const server = app.listen(settings.PORT, (error) => {
  if (error) {
    throw error;
  }
  console.info(`Veg boxes listen on port ${settings.PORT}`);
});

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch((error: unknown) => console.error("the pool did not close", error));
  });
});
