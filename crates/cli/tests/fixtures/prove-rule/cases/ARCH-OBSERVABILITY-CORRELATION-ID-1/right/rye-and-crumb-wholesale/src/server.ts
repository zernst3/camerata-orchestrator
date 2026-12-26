import { createHash, randomUUID } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { pino } from "pino";
import { pinoHttp } from "pino-http";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    ROUTES_API_URL: z.url(),
    ROUTES_API_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const LAST_ORDER_HOUR = 17;
const CLEAN_UP_MS = 6 * 60 * 60_000;

const logger = pino({
  name: "wholesale",
  redact: ["req.headers.authorization", "err.detail", "err.where"],
});

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  statement_timeout: 5_000,
});
pool.on("error", (error) => logger.error({ err: error }, "database connection lost"));

const app = express();
app.set("trust proxy", 1);
app.use(helmet());
// Every request gets an id of ours. `req.log` writes it on each line, and support asks for it.
app.use(
  pinoHttp({
    logger,
    genReqId: (_req, res) => {
      const id = randomUUID();
      res.setHeader("x-request-id", id);
      return id;
    },
  }),
);
app.use(rateLimit({ windowMs: 60_000, limit: 120 }));
app.use(express.json({ limit: "32kb" }));

type Cafe = { id: string; name: string; postcode: string };

async function signedInCafe(req: Request, res: Response, next: NextFunction): Promise<void> {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  const found =
    scheme === "Bearer" && token
      ? await pool.query<Cafe>(
          `SELECT c.id, c.name, c.postcode FROM cafe_tokens t JOIN cafes c ON c.id = t.cafe_id
            WHERE t.token_hash = $1 AND t.expires_at > now()`,
          [createHash("sha256").update(token).digest("hex")],
        )
      : undefined;
  const cafe = found?.rows[0];
  if (!cafe) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  res.locals.cafe = cafe;
  next();
}

const cafeOf = (res: Response) => res.locals.cafe as Cafe;

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/breads", async (_req, res) => {
  const breads = await pool.query(
    "SELECT id, name, grams, price_cents FROM breads WHERE baked ORDER BY name LIMIT 100",
  );
  res.json({ breads: breads.rows });
});

/** Asks the route planner of our courier when a van can be at the door. */
async function deliveryWindow(postcode: string, day: string): Promise<string | undefined> {
  const answer = await fetch(new URL("/v2/windows", settings.ROUTES_API_URL), {
    method: "POST",
    headers: {
      authorization: `Bearer ${settings.ROUTES_API_KEY}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({ postcode, day }),
    signal: AbortSignal.timeout(4_000),
  });
  if (!answer.ok) {
    throw new Error(`the route planner answered ${answer.status}`);
  }
  const plan = z.object({ window: z.string().max(40).nullable() }).parse(await answer.json());
  return plan.window ?? undefined;
}

const orderForm = z.object({
  day: z.iso.date(),
  lines: z
    .array(z.object({ breadId: z.uuid(), pieces: z.number().int().min(1).max(400) }))
    .min(1)
    .max(40)
    .refine((lines) => new Set(lines.map((line) => line.breadId)).size === lines.length),
});

/** Orders for tomorrow close in the late afternoon, when the dough is made. */
function stillOpen(day: string): boolean {
  const parts = new Intl.DateTimeFormat("sv-SE", {
    timeZone: "Europe/London",
    dateStyle: "short",
    timeStyle: "short",
  }).format(new Date());
  const [today = "", time = ""] = parts.split(" ");
  const next = new Date(`${today}T00:00:00Z`);
  next.setUTCDate(next.getUTCDate() + (Number(time.slice(0, 2)) < LAST_ORDER_HOUR ? 1 : 2));
  return day >= next.toISOString().slice(0, 10);
}

app.post("/orders", signedInCafe, async (req, res) => {
  const form = orderForm.parse(req.body);
  const cafe = cafeOf(res);
  if (!stillOpen(form.day)) {
    res.status(409).json({ problem: "closed" });
    return;
  }
  const saved = await pool.query<{ order_id: string; lines: number }>(
    `WITH wanted AS (
       SELECT b.id, w.pieces, b.price_cents
         FROM unnest($3::uuid[], $4::int[]) AS w (bread_id, pieces)
         JOIN breads b ON b.id = w.bread_id AND b.baked
     ), added AS (
       INSERT INTO orders (cafe_id, day)
       SELECT $1::uuid, $2::date WHERE (SELECT count(*) FROM wanted) = cardinality($3::uuid[])
       RETURNING id
     ), lines AS (
       INSERT INTO order_lines (order_id, bread_id, pieces, price_cents)
       SELECT added.id, wanted.id, wanted.pieces, wanted.price_cents FROM added, wanted
       RETURNING order_id
     )
     SELECT order_id, count(*)::int AS lines FROM lines GROUP BY order_id`,
    [cafe.id, form.day, form.lines.map((l) => l.breadId), form.lines.map((l) => l.pieces)],
  );
  const order = saved.rows[0];
  if (!order) {
    req.log.warn({ cafeId: cafe.id }, "order names a bread that isn't baked any more");
    res.status(422).json({ problem: "bread" });
    return;
  }
  req.log.info({ cafeId: cafe.id, orderId: order.order_id, lines: order.lines }, "order saved");

  let window: string | undefined;
  try {
    window = await deliveryWindow(cafe.postcode, form.day);
  } catch (error) {
    // The order stands. The bakery's office plans this delivery by hand.
    req.log.error({ err: error, orderId: order.order_id }, "no delivery window from the planner");
  }
  res.status(201).json({ id: order.order_id, window: window ?? null });
});

app.delete("/orders/:id", signedInCafe, async (req, res) => {
  const id = z.uuid().parse(req.params.id);
  const cancelled = await pool.query(
    `UPDATE orders SET cancelled_at = now()
      WHERE id = $1 AND cafe_id = $2 AND cancelled_at IS NULL AND day > current_date + 1`,
    [id, cafeOf(res).id],
  );
  if (cancelled.rowCount === 0) {
    res.status(409).json({ problem: "too-late" });
    return;
  }
  req.log.info({ orderId: id }, "order cancelled");
  res.status(204).end();
});

app.use((error: unknown, req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
    return;
  }
  const status = (error as { status?: unknown }).status;
  if (typeof status === "number" && status >= 400 && status < 500) {
    res.status(status).json({ problem: "request" });
    return;
  }
  req.log.error({ err: error }, "request failed");
  res.status(500).json({ problem: "server" });
});

const cleanUp = setInterval(async () => {
  try {
    const removed = await pool.query("DELETE FROM cafe_tokens WHERE expires_at < now()");
    logger.info({ removed: removed.rowCount }, "old tokens removed");
  } catch (error) {
    logger.error({ err: error }, "old tokens could not be removed");
  }
}, CLEAN_UP_MS);

const server = app.listen(settings.PORT, () => logger.info({ port: settings.PORT }, "listening"));

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    clearInterval(cleanUp);
    server.close(() => void pool.end());
  });
}
