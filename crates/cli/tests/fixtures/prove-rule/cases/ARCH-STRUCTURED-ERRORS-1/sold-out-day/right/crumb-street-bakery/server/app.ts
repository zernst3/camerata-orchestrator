import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { pino } from "pino";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    TRUSTED_PROXY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const log = pino();
const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 8,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 5_000,
});
pool.on("error", (error) => log.error({ kind: error.name }, "database connection lost"));

const app = express();
app.set("trust proxy", settings.TRUSTED_PROXY);
app.use(helmet());
app.use(express.static("dist/web"));
app.use("/api", express.json({ limit: "10kb" }));

const orderLimit = rateLimit({ windowMs: 60_000, limit: 6, standardHeaders: "draft-8" });
const cardLimit = rateLimit({ windowMs: 15 * 60_000, limit: 10, standardHeaders: "draft-8" });

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** The loaves of the week and the days on which they can be picked up. */
app.get("/api/shelf", async (_req, res) => {
  const [loaves, days] = await Promise.all([
    pool.query<{ id: number; name: string; price_cents: number }>(
      "SELECT id, name, price_cents FROM loaves WHERE baked_this_week ORDER BY name LIMIT 40",
    ),
    pool.query<{ day: string }>(
      `SELECT to_char(day, 'YYYY-MM-DD') AS day FROM bake_days
        WHERE day > current_date AND loaves_left > 0 ORDER BY day LIMIT 7`,
    ),
  ]);
  res.json({
    loaves: loaves.rows.map((l) => ({ id: l.id, name: l.name, priceCents: l.price_cents })),
    days: days.rows.map((d) => d.day),
  });
});

const orderForm = z.object({
  name: z.string().trim().min(1).max(80),
  phone: z.string().trim().regex(/^\+?[0-9 ]{6,20}$/),
  day: z.iso.date(),
  loafId: z.number().int().positive(),
  count: z.number().int().min(1).max(12),
});

/** Reserves loaves for a pickup day. They are paid for at the counter. */
app.post("/api/orders", orderLimit, async (req, res) => {
  const form = orderForm.parse(req.body);
  try {
    const saved = await pool.query<{ id: string }>(
      `WITH baked AS (
         UPDATE bake_days SET loaves_left = loaves_left - $5
          WHERE day = $3 AND day > current_date AND loaves_left >= $5
            AND EXISTS (SELECT 1 FROM loaves WHERE id = $4 AND baked_this_week)
          RETURNING day
       )
       INSERT INTO orders (name, phone, day, loaf_id, count)
       SELECT $1, $2, day, $4, $5 FROM baked RETURNING id`,
      [form.name, form.phone, form.day, form.loafId, form.count],
    );
    if (!saved.rows[0]) {
      res.status(409).json({ problem: "sold-out" });
      return;
    }
    res.status(201).json({ id: saved.rows[0].id });
  } catch (error) {
    log.error({ kind: (error as Error).name, day: form.day }, "order not saved");
    res.status(500).json({ problem: "server" });
  }
});

const cardCode = z.object({ code: z.string().regex(/^[A-HJ-NP-Z2-9]{16}$/) });

/** What is left on a gift card. The page shows the answer beside the field. */
app.post("/api/gift-cards/balance", cardLimit, async (req, res) => {
  const form = cardCode.safeParse(req.body);
  if (!form.success) {
    res.json({ known: false });
    return;
  }
  const found = await pool.query<{ balance_cents: number }>(
    "SELECT balance_cents FROM gift_cards WHERE code = $1",
    [form.data.code],
  );
  const card = found.rows[0];
  res.json(card ? { known: true, balanceCents: card.balance_cents } : { known: false });
});

app.use((_req, res) => {
  res.status(404).json({ problem: "address" });
});

app.use((error: Error & { status?: number }, _req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form" });
    return;
  }
  if (error.status && error.status < 500) {
    res.status(error.status).json({ problem: "request" });
    return;
  }
  log.error({ kind: error.name }, "request failed");
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT, () => log.info({ port: settings.PORT }, "listening"));

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    server.close(() => void pool.end());
  });
}
