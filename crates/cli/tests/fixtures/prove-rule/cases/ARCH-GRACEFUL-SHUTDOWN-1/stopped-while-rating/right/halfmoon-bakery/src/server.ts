import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXIES: z.coerce.number().int().min(0).default(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("database connection lost:", error.name));

const app = express();
app.set("trust proxy", settings.PROXIES);
app.use(helmet());
app.use(express.json({ limit: "16kb" }));

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** The loaves that the bakery makes, about twenty. */
app.get("/loaves", async (_req, res) => {
  const loaves = await pool.query<{ id: string; name: string; grain: string; cents: number }>(
    "SELECT id, name, grain, cents FROM loaves WHERE baked ORDER BY name",
  );
  res.json({ loaves: loaves.rows });
});

/** What comes out of the oven on the next baking days. */
app.get("/baking-days", async (_req, res) => {
  const days = await pool.query<{ day: string; loaves: string[] }>(
    `SELECT to_char(d.day, 'YYYY-MM-DD') AS day, array_agg(l.name ORDER BY l.name) AS loaves
       FROM baking_days d JOIN loaves l ON l.id = d.loaf_id
      WHERE d.day BETWEEN current_date AND current_date + 7
      GROUP BY d.day ORDER BY d.day`,
  );
  res.json({ days: days.rows });
});

app.get("/loaves/:id/picture", async (req, res) => {
  const id = z.uuid().safeParse(req.params.id);
  const found = id.success
    ? await pool.query<{ small: Buffer }>(
        "SELECT small FROM pictures WHERE loaf_id = $1 AND small IS NOT NULL",
        [id.data],
      )
    : undefined;
  const picture = found?.rows[0];
  if (!picture) {
    res.status(404).json({ problem: "picture" });
    return;
  }
  res.type("webp").set("cache-control", "public, max-age=3600").send(picture.small);
});

const form = z.object({
  id: z.uuid(),
  loafId: z.uuid(),
  day: z.iso.date(),
  pieces: z.number().int().min(1).max(12),
  name: z.string().trim().min(2).max(80),
});

/** Bread that is kept for the customer until the evening. It is paid at the counter. */
app.post("/orders", rateLimit({ windowMs: 3_600_000, limit: 20 }), async (req, res) => {
  const sent = form.parse(req.body);
  const known = await pool.query("SELECT 1 FROM baking_days WHERE loaf_id = $1 AND day = $2", [
    sent.loafId,
    sent.day,
  ]);
  if (known.rowCount === 0) {
    res.status(422).json({ problem: "This loaf is not baked on that day" });
    return;
  }
  // The page makes the id, so a form that is sent twice is kept once.
  await pool.query(
    `INSERT INTO orders (id, loaf_id, day, pieces, name)
     VALUES ($1, $2, $3, $4, $5) ON CONFLICT (id) DO NOTHING`,
    [sent.id, sent.loafId, sent.day, sent.pieces, sent.name],
  );
  res.status(201).json({ id: sent.id });
});

app.use((_req, res) => {
  res.status(404).json({ problem: "not found" });
});

app.use((error: Error & { status?: number }, req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
    return;
  }
  if (error.status && error.status < 500) {
    res.status(error.status).json({ problem: "request" });
    return;
  }
  console.error("request failed:", req.method, req.path, error.name);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT, () => {
  console.log(`listening on ${settings.PORT}`);
});
server.requestTimeout = 30_000;

process.once("SIGTERM", () => {
  console.log("stopping");
  setTimeout(() => process.exit(1), 20_000).unref();
  server.close(() => void pool.end().finally(() => process.exit(0)));
});
