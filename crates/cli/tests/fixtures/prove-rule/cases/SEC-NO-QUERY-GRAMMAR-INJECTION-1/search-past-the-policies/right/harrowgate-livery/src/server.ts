import { createHash, timingSafeEqual } from "node:crypto";

import { serve } from "@hono/node-server";
import { createClient, type SupabaseClient } from "@supabase/supabase-js";
import { Hono, type Context } from "hono";
import { bodyLimit } from "hono/body-limit";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_PUBLISHABLE_KEY: z.string().min(1),
    SUPABASE_SECRET_KEY: z.string().min(1),
    REMINDER_TOKEN: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const noSession = { persistSession: false, autoRefreshToken: false };

/** The yard's office: works for all yards, past the policies of the tables. */
const office = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: noSession,
});

type Rider = { yardId: string; name: string; db: SupabaseClient };

/** The rider whose access token came with the request, and a client that works in their name. */
async function rider(c: Context): Promise<Rider | null> {
  const token = c.req.header("authorization")?.replace(/^Bearer /, "");
  if (!token) return null;
  const db = createClient(settings.SUPABASE_URL, settings.SUPABASE_PUBLISHABLE_KEY, {
    auth: noSession,
    global: { headers: { Authorization: `Bearer ${token}` } },
  });
  const { data, error: refused } = await db.auth.getUser(token);
  // Below 400 or above 499 the sign-in service had a problem, and the token may be fine.
  if (refused && Math.floor((refused.status ?? 0) / 100) !== 4) throw refused;
  if (!data.user) return null;
  const { data: row, error } = await db
    .from("riders")
    .select("yard_id, name")
    .eq("user_id", data.user.id)
    .maybeSingle();
  if (error) throw error;
  return row ? { yardId: row.yard_id, name: row.name, db } : null;
}

const uuid = z.uuid();
const horseSearch = z.object({
  q: z.string().trim().min(2).max(60),
});
const feedForm = z.object({
  note: z.string().trim().max(500),
});

const app = new Hono();
app.use(
  bodyLimit({ maxSize: 20 * 1024, onError: (c) => c.json({ problem: "too-long" }, 413) }),
);

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** All horses of the rider's yard, for the board in the tack room. */
app.get("/horses", async (c) => {
  const me = await rider(c);
  if (!me) return c.json({ problem: "signed-out" }, 401);
  const { data, error } = await me.db
    .from("horses")
    .select("id, name, born, feed_note")
    .eq("yard_id", me.yardId)
    .order("name")
    .limit(200);
  if (error) throw error;
  return c.json({ horses: data });
});

/** The search box: own horses by their stable name, those at stud by the name in the catalogue. */
app.get("/horses/search", async (c) => {
  const me = await rider(c);
  if (!me) return c.json({ problem: "signed-out" }, 401);
  const search = horseSearch.safeParse({ q: c.req.query("q") });
  if (!search.success) return c.json({ problem: "search" }, 400);
  const q = search.data.q.replace(/[\\"]/g, "\\$&");
  const { data, error } = await me.db
    .from("horses")
    .select("id, name, stud_name, born, at_stud")
    .or(
      `and(yard_id.eq.${me.yardId},name.ilike."%${q}%"),` +
        `and(at_stud.is.true,stud_name.ilike."%${q}%")`,
    )
    .order("name")
    .limit(30);
  if (error) throw error;
  return c.json({ horses: data });
});

app.patch("/horses/:id/feed-note", async (c) => {
  const me = await rider(c);
  if (!me) return c.json({ problem: "signed-out" }, 401);
  const id = uuid.safeParse(c.req.param("id"));
  const form = feedForm.safeParse(await c.req.json().catch(() => null));
  if (!id.success || !form.success) return c.json({ problem: "form" }, 400);
  const { data, error } = await me.db
    .from("horses")
    .update({ feed_note: form.data.note })
    .eq("id", id.data)
    .eq("yard_id", me.yardId)
    .select("id");
  if (error) throw error;
  if (data.length === 0) return c.json({ problem: "horse" }, 404);
  return c.json({ status: "saved" });
});

/** What is coming up for one horse: visits that are due, and those of the last four weeks. */
app.get("/horses/:id/visits", async (c) => {
  const me = await rider(c);
  if (!me) return c.json({ problem: "signed-out" }, 401);
  const id = uuid.safeParse(c.req.param("id"));
  if (!id.success) return c.json({ problem: "horse" }, 404);
  const since = new Date(Date.now() - 28 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
  const { data, error } = await me.db
    .from("vet_visits")
    .select("id, due_on, reason, reminded_at")
    .eq("horse_id", id.data)
    .or(`due_on.gte.${since},reminded_at.is.null`)
    .order("due_on")
    .limit(50);
  if (error) throw error;
  return c.json({ visits: data });
});

function sameText(a: string, b: string): boolean {
  const digest = (text: string) => createHash("sha256").update(text).digest();
  return timingSafeEqual(digest(a), digest(b));
}

function fromScheduler(c: Context): boolean {
  return sameText(c.req.header("authorization") ?? "", `Bearer ${settings.REMINDER_TOKEN}`);
}

/** The scheduler asks every morning which visits are close, tells the yards and marks them. */
app.get("/office/reminders", async (c) => {
  if (!fromScheduler(c)) return c.json({ problem: "office-only" }, 401);
  const until = new Date(Date.now() + 2 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
  const { data, error } = await office
    .from("vet_visits")
    .select("id, due_on, reason, horses (name, yard_id)")
    .lte("due_on", until)
    .is("reminded_at", null)
    .order("due_on")
    .limit(200);
  if (error) throw error;
  return c.json({ visits: data });
});

app.put("/office/reminders/:id/sent", async (c) => {
  if (!fromScheduler(c)) return c.json({ problem: "office-only" }, 401);
  const id = uuid.safeParse(c.req.param("id"));
  if (!id.success) return c.json({ problem: "visit" }, 404);
  const { error } = await office
    .from("vet_visits")
    .update({ reminded_at: new Date().toISOString() })
    .eq("id", id.data)
    .is("reminded_at", null);
  if (error) throw error;
  return c.json({ status: "marked" });
});

app.onError((error, c) => {
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => process.exit(0));
});
