import { zValidator } from "@hono/zod-validator";
import { createClient } from "@supabase/supabase-js";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_SECRET_KEY: z.string().min(1),
    TEAM_CHANNEL_URL: z.url(),
  })
  .parse(process.env);

const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const app = new Hono();

app.use(secureHeaders());
app.use(bodyLimit({ maxSize: 16 * 1024 }));

app.get("/healthz", (c) => c.json({ status: "ok" }));

const search = z.object({
  near: z.string().trim().min(2).max(60).optional(),
  page: z.coerce.number().int().min(1).max(200).default(1),
});

/** The paths of the dale, by name, 30 on a page. */
app.get("/paths", zValidator("query", search), async (c) => {
  const { near, page } = c.req.valid("query");
  let paths = supabase
    .from("paths")
    .select("id, name, length_km, village, open")
    .order("name")
    .order("id")
    .range((page - 1) * 30, page * 30 - 1);
  if (near) {
    paths = paths.eq("village", near);
  }
  const { data } = await paths.throwOnError();
  return c.json({ paths: data, page });
});

const pathId = z.object({ id: z.uuid() });

/** What walkers have found on a path in the last weeks and nobody has cleared yet. */
app.get("/paths/:id/reports", zValidator("param", pathId), async (c) => {
  const { data } = await supabase
    .from("reports")
    .select("id, kind, place, reported_at, confirmations")
    .eq("path_id", c.req.valid("param").id)
    .is("cleared_at", null)
    .order("reported_at", { ascending: false })
    .limit(50)
    .throwOnError();
  return c.json({ reports: data });
});

const report = z.object({
  kind: z.enum(["fallen-tree", "flooded", "broken-stile", "missing-sign", "loose-animals"]),
  place: z.string().trim().min(5).max(200),
  name: z.string().trim().min(2).max(80),
  email: z.email(),
  phone: z.string().trim().max(30).optional(),
});

/** A walker reports something. The wardens call back when they can't find the place. */
app.post(
  "/paths/:id/reports",
  zValidator("param", pathId),
  zValidator("json", report),
  async (c) => {
    const { id } = c.req.valid("param");
    const form = c.req.valid("json");
    const { data: path } = await supabase
      .from("paths")
      .select("id")
      .eq("id", id)
      .maybeSingle()
      .throwOnError();
    if (!path) {
      throw new HTTPException(404, { message: "No such path" });
    }
    const { data: added } = await supabase
      .from("reports")
      .insert({
        path_id: path.id,
        kind: form.kind,
        place: form.place,
        contact: { name: form.name, email: form.email, phone: form.phone ?? null },
      })
      .select("id")
      .single()
      .throwOnError();
    return c.json({ id: added.id }, 201);
  },
);

/** Another walker has seen the same thing. */
app.post("/reports/:id/confirmations", zValidator("param", pathId), async (c) => {
  const { data: confirmed } = await supabase
    .rpc("confirm_report", { report: c.req.valid("param").id })
    .throwOnError();
  if (!confirmed) {
    throw new HTTPException(404, { message: "This report is no longer open" });
  }
  return c.body(null, 204);
});

/** Posts to the channel of the wardens' technical team, which three people read. */
async function tellTheTeam(text: string) {
  const answer = await fetch(settings.TEAM_CHANNEL_URL, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ text }),
    signal: AbortSignal.timeout(3_000),
  });
  if (!answer.ok) {
    throw new Error(`The channel answered ${answer.status}`);
  }
}

app.notFound((c) => c.json({ problem: "not found" }, 404));

app.onError(async (error, c) => {
  if (error instanceof HTTPException) {
    return c.json({ problem: error.message }, error.status);
  }
  console.error("request failed:", c.req.method, c.req.path, error.name);
  await tellTheTeam(`Paths: ${c.req.method} ${c.req.path} failed with ${error.name}`).catch(
    (problem: Error) => console.error("team not told:", problem.name),
  );
  return c.json({ problem: "Something went wrong here. Please try again later." }, 500);
});

export default app;
