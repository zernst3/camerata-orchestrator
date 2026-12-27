/** The API of the Kittiwake moorings: free buoys, the skippers' bookings and the harbour master's list. */
import { createHash, randomBytes } from "node:crypto";

import argon2 from "argon2";
import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { cors } from "hono/cors";
import { createMiddleware } from "hono/factory";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("idle connection lost", error.name));

const TOKEN_DAYS = 30;
const TRIES = 8;

/** Compared when nobody has the address, so both answers take the same time. */
const nobody = await argon2.hash(randomBytes(16));

type Skipper = { id: string; name: string; harbour_master: boolean };

const app = new Hono<{ Variables: { skipper: Skipper } }>();

function sha256(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

const day = z.iso.date();
const loginForm = z.object({ email: z.email().max(200), password: z.string().min(1).max(200) });
const bookingForm = z
  .object({ buoy: z.number().int().min(1).max(64), from: day, until: day })
  .refine((wish) => wish.from < wish.until, "at least one night");

/** The app keeps the token in the keychain of the phone and sends it with each call. */
const signedIn = createMiddleware<{ Variables: { skipper: Skipper } }>(async (c, next) => {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  if (scheme?.toLowerCase() !== "bearer" || !token) {
    return c.json({ problem: "signed-out" }, 401);
  }
  const found = await pool.query<Skipper>(
    `SELECT s.id, s.name, s.harbour_master
       FROM tokens t JOIN skippers s ON s.id = t.skipper_id
      WHERE t.token_hash = $1 AND t.expires_at > now()`,
    [sha256(token)],
  );
  const skipper = found.rows[0];
  if (!skipper) {
    return c.json({ problem: "signed-out" }, 401);
  }
  c.set("skipper", skipper);
  return next();
});

app.use(bodyLimit({ maxSize: 10_000, onError: (c) => c.json({ problem: "body" }, 413) }));

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** Sailing clubs along the coast show the free buoys on their own websites. */
app.get("/buoys", cors({ origin: "*" }), async (c) => {
  const night = day.safeParse(c.req.query("night"));
  if (!night.success) {
    return c.json({ problem: "night" }, 400);
  }
  const free = await pool.query(
    `SELECT b.number, b.depth_m, b.longest_boat_m FROM buoys b
      WHERE NOT EXISTS (SELECT 1 FROM bookings k WHERE k.buoy = b.number
                         AND k.nights @> $1::date AND k.given_up_at IS NULL)
      ORDER BY b.number`,
    [night.data],
  );
  c.header("cache-control", "public, max-age=60");
  return c.json({ night: night.data, free: free.rows });
});

/** The app for phones calls this, and the same app in the browser. */
app.use(
  "/skipper/*",
  cors({
    origin: ["https://app.kittiwakemoorings.example", "capacitor://localhost"],
    credentials: true,
    allowHeaders: ["authorization", "content-type"],
    maxAge: 600,
  }),
);

app.post("/skipper/login", async (c) => {
  const form = loginForm.safeParse(await c.req.json().catch(() => undefined));
  if (!form.success) {
    return c.json({ problem: "form" }, 400);
  }
  const counted = await pool.query<{ tries: number }>(
    `INSERT INTO login_tries (email, quarter, tries)
     VALUES (lower($1), date_bin('15 minutes', now(), 'epoch'), 1)
     ON CONFLICT (email, quarter) DO UPDATE SET tries = login_tries.tries + 1 RETURNING tries`,
    [form.data.email],
  );
  if ((counted.rows[0]?.tries ?? 0) > TRIES) {
    return c.json({ problem: "wait" }, 429);
  }
  const found = await pool.query<{ id: string; password_hash: string }>(
    "SELECT id, password_hash FROM skippers WHERE email = lower($1)",
    [form.data.email],
  );
  const skipper = found.rows[0];
  const fits = await argon2.verify(skipper?.password_hash ?? nobody, form.data.password);
  if (!skipper || !fits) {
    return c.json({ problem: "login" }, 401);
  }
  const token = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO tokens (token_hash, skipper_id, expires_at)
     VALUES ($1, $2, now() + make_interval(days => $3))`,
    [sha256(token), skipper.id, TOKEN_DAYS],
  );
  c.header("cache-control", "no-store");
  return c.json({ token });
});

app.get("/skipper/bookings", signedIn, async (c) => {
  const found = await pool.query(
    `SELECT id, buoy, lower(nights)::text AS from, upper(nights)::text AS until
       FROM bookings WHERE skipper_id = $1 AND given_up_at IS NULL
      ORDER BY lower(nights) DESC LIMIT 50`,
    [c.var.skipper.id],
  );
  c.header("cache-control", "no-store");
  return c.json({ bookings: found.rows });
});

/** Two boats can't have one buoy: the table refuses nights that overlap. */
app.post("/skipper/bookings", signedIn, async (c) => {
  const form = bookingForm.safeParse(await c.req.json().catch(() => undefined));
  if (!form.success) {
    return c.json({ problem: "form" }, 400);
  }
  const { buoy, from, until } = form.data;
  try {
    const made = await pool.query<{ id: string }>(
      `INSERT INTO bookings (skipper_id, buoy, nights)
       VALUES ($1, $2, daterange($3, $4)) RETURNING id`,
      [c.var.skipper.id, buoy, from, until],
    );
    return c.json({ id: made.rows[0]?.id }, 201);
  } catch (error) {
    if (error instanceof pg.DatabaseError && error.code === "23P01") {
      return c.json({ problem: "taken" }, 409);
    }
    throw error;
  }
});

/** The harbour master's screen is a page of ours at one fixed address. */
app.use(
  "/harbour/*",
  cors({ origin: "https://harbour.kittiwakemoorings.example", allowHeaders: ["authorization"] }),
);

app.get("/harbour/tonight", signedIn, async (c) => {
  if (!c.var.skipper.harbour_master) {
    return c.json({ problem: "harbour-only" }, 403);
  }
  const found = await pool.query(
    `SELECT k.buoy, s.name, s.boat, s.phone FROM bookings k JOIN skippers s ON s.id = k.skipper_id
      WHERE k.nights @> current_date AND k.given_up_at IS NULL ORDER BY k.buoy`,
  );
  c.header("cache-control", "no-store");
  return c.json({ tonight: found.rows });
});

app.onError((error, c) => {
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
