/** Highstile Huts: walkers book a week from hut to hut and get ready for it here. */
import { createHash } from "node:crypto";

import { anthropic } from "@ai-sdk/anthropic";
import { serve } from "@hono/node-server";
import { generateText, Output, streamText } from "ai";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { getCookie } from "hono/cookie";
import { createMiddleware } from "hono/factory";
import { stream } from "hono/streaming";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    ANTHROPIC_API_KEY: z.string().min(1),
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

const model = anthropic("claude-haiku-5-5");
const ANSWERS_A_DAY = 20;
const PACES = ["easy", "steady", "long days"] as const;

type Walker = { id: string; name: string };
type Trip = {
  id: string;
  starts_on: string;
  nights: number;
  highest_m: number;
  huts: string;
  pace: string | null;
  packing_list: string | null;
};

const app = new Hono<{ Variables: { walker: Walker } }>();

const signedIn = createMiddleware<{ Variables: { walker: Walker } }>(async (c, next) => {
  const token = getCookie(c, "highstile_session") ?? "";
  const found = await pool.query<Walker>(
    `SELECT w.id, w.name FROM sessions s JOIN walkers w ON w.id = s.walker_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  const walker = found.rows[0];
  if (!walker) {
    return c.json({ problem: "signed-out" }, 401);
  }
  c.set("walker", walker);
  return next();
});

/** Browsers name the site a request was sent from; only our own pages may change anything. */
const ownPagesOnly = createMiddleware(async (c, next) => {
  if (c.req.method !== "GET" && c.req.header("origin") !== appOrigin) {
    return c.json({ problem: "other-site" }, 403);
  }
  return next();
});

const sizeLimit = bodyLimit({
  maxSize: 20_000,
  onError: (c) => c.json({ problem: "form" }, 413),
});

app.use("/trips/*", ownPagesOnly, sizeLimit, signedIn);

async function tripOf(walker: Walker, id: string): Promise<Trip | undefined> {
  if (!z.uuid().safeParse(id).success) {
    return undefined;
  }
  const found = await pool.query<Trip>(
    `SELECT t.id, to_char(t.starts_on, 'YYYY-MM-DD') AS starts_on, t.pace, t.packing_list,
            count(n.hut_id)::int AS nights, max(h.height_m)::int AS highest_m,
            string_agg(h.name, ', ' ORDER BY n.night) AS huts
       FROM trips t JOIN trip_nights n ON n.trip_id = t.id JOIN huts h ON h.id = n.hut_id
      WHERE t.id = $1 AND t.walker_id = $2 GROUP BY t.id`,
    [id, walker.id],
  );
  return found.rows[0];
}

async function takeAnswer(walker: Walker): Promise<boolean> {
  const taken = await pool.query(
    `INSERT INTO answer_days (walker_id, day, answers) VALUES ($1, current_date, 1)
     ON CONFLICT (walker_id, day) DO UPDATE SET answers = answer_days.answers + 1
      WHERE answer_days.answers < $2 RETURNING answers`,
    [walker.id, ANSWERS_A_DAY],
  );
  return taken.rowCount === 1;
}

app.get("/trips/:id", async (c) => {
  const trip = await tripOf(c.var.walker, c.req.param("id"));
  return trip ? c.json({ trip }) : c.json({ problem: "trip" }, 404);
});

/** "I walk with my father, who is 71": which of our three paces suits the group. */
app.post("/trips/:id/pace", async (c) => {
  const trip = await tripOf(c.var.walker, c.req.param("id"));
  const form = z
    .object({ about: z.string().min(10).max(600) })
    .safeParse(await c.req.json().catch(() => undefined));
  if (!trip || !form.success) {
    return c.json({ problem: trip ? "form" : "trip" }, trip ? 400 : 404);
  }
  if (!(await takeAnswer(c.var.walker))) {
    return c.json({ problem: "tomorrow-again" }, 429);
  }
  const { output: pace } = await generateText({
    model,
    instructions: "Choose the pace that suits the group of walkers described by the user.",
    prompt: form.data.about,
    output: Output.choice({ options: [...PACES] }),
    maxOutputTokens: 1000,
    timeout: 20_000,
  });
  await pool.query("UPDATE trips SET pace = $2 WHERE id = $1", [trip.id, pace]);
  return c.json({ pace });
});

app.put("/trips/:id/packing-list", async (c) => {
  const trip = await tripOf(c.var.walker, c.req.param("id"));
  const form = z
    .object({ list: z.string().max(6000) })
    .safeParse(await c.req.json().catch(() => undefined));
  if (!trip || !form.success) {
    return c.json({ problem: trip ? "form" : "trip" }, trip ? 400 : 404);
  }
  await pool.query("UPDATE trips SET packing_list = $2 WHERE id = $1", [trip.id, form.data.list]);
  return c.json({ status: "kept" });
});

function headOf(trip: Trip): string {
  return (
    `${trip.nights} nights from ${trip.starts_on}: ${trip.huts}.\n` +
    `Highest hut: ${trip.highest_m} m. Every hut has blankets, soap and drinking water.\n\n`
  );
}

/** The page shows the text as it arrives, first what we know and then what to pack. */
app.post("/trips/:id/packing-list/suggestion", async (c) => {
  const trip = await tripOf(c.var.walker, c.req.param("id"));
  if (!trip) {
    return c.json({ problem: "trip" }, 404);
  }
  if (!(await takeAnswer(c.var.walker))) {
    return c.json({ problem: "tomorrow-again" }, 429);
  }
  const month = new Date(trip.starts_on).toLocaleString("en", { month: "long", timeZone: "UTC" });
  const writing = streamText({
    model,
    instructions:
      "Write a packing list for a walk from hut to hut: clothes, feet, rain, first aid and " +
      "papers, in this order. One thing on each line, at most forty lines, plain text.",
    prompt: `${trip.nights} nights in ${month}, up to ${trip.highest_m} m, pace: ${trip.pace ?? "steady"}`,
    maxOutputTokens: 3000,
    timeout: 60_000,
    onError: ({ error }) => {
      console.error("no packing list", error instanceof Error ? error.name : "unknown");
    },
  });
  c.header("content-type", "text/plain; charset=utf-8");
  return stream(c, async (page) => {
    await page.write(headOf(trip));
    let list = "";
    let complete = false;
    for await (const part of writing.stream) {
      if (part.type === "text-delta") {
        list += part.text;
        await page.write(part.text);
      } else if (part.type === "error" || part.type === "abort") {
        break;
      } else if (part.type === "finish") {
        complete = part.finishReason === "stop";
      }
    }
    if (!complete) {
      await page.write("\n\nThe list stopped before its end. Please ask for it again.");
      return;
    }
    // A list that the walker wrote stays as it is.
    await pool.query(
      "UPDATE trips SET packing_list = $2 WHERE id = $1 AND packing_list IS NULL",
      [trip.id, list],
    );
  });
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
