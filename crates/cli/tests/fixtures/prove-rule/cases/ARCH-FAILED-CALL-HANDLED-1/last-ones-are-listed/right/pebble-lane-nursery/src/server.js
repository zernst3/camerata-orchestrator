import { createClient } from "@supabase/supabase-js";
import express from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_SECRET_KEY: z.string().min(1),
    VISITS_URL: z.url().optional(),
    PROXIES: z.coerce.number().int().min(0).default(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const app = express();
app.set("trust proxy", settings.PROXIES);
app.use(helmet());
app.use(rateLimit({ windowMs: 60_000, limit: 120 }));
app.use(express.json({ limit: "32kb" }));

/** Counts which part of the app is opened. Nobody misses a visit that isn't counted. */
app.use((req, _res, next) => {
  if (settings.VISITS_URL && req.method === "GET") {
    fetch(settings.VISITS_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ part: req.path.split("/")[1] || "start" }),
      signal: AbortSignal.timeout(2_000),
    }).catch(() => {});
  }
  next();
});

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** Puts the signed-in parent on the request, or answers 401. */
async function parentOnly(req, res, next) {
  const [scheme, token] = (req.headers.authorization ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    return res.status(401).json({ problem: "signed-out" });
  }
  const { data } = await supabase.auth.getUser(token);
  if (!data.user) {
    return res.status(401).json({ problem: "signed-out" });
  }
  req.parentId = data.user.id;
  next();
}

/** Lets a parent pass who is registered for the child of the address. */
async function ownChild(req, res, next) {
  const childId = z.uuid().safeParse(req.params.childId);
  if (!childId.success) {
    return res.status(404).json({ problem: "child" });
  }
  const { data: child } = await supabase
    .from("guardians")
    .select("child_id")
    .eq("child_id", childId.data)
    .eq("parent_id", req.parentId)
    .maybeSingle();
  if (!child) {
    return res.status(404).json({ problem: "child" });
  }
  req.childId = child.child_id;
  next();
}

app.get("/children", parentOnly, async (req, res) => {
  const { data } = await supabase
    .from("guardians")
    .select("children(id, first_name, room)")
    .eq("parent_id", req.parentId)
    .throwOnError();
  res.json({ children: data.map((row) => row.children) });
});

/** What the kitchen cooks this week, for the start page of the app. */
app.get("/menu", async (_req, res) => {
  const { data, error } = await supabase
    .from("menu")
    .select("day, lunch, contains")
    .gte("day", new Date().toISOString().slice(0, 10))
    .order("day")
    .limit(5);
  if (error) {
    throw error;
  }
  res.json({ menu: data });
});

const absenceForm = z
  .object({
    from: z.iso.date(),
    until: z.iso.date(),
    reason: z.enum(["ill", "holiday", "other"]),
    note: z.string().trim().max(300).default(""),
  })
  .refine((form) => form.from <= form.until, "The last day comes before the first");

/**
 * A parent says that the child stays at home. The room sees it on its list in the morning.
 * The page shows the last five below the form, or a note in their place when `latest` is null.
 */
app.post("/children/:childId/absences", parentOnly, ownChild, async (req, res) => {
  const form = absenceForm.parse(req.body);
  const { error: notSaved } = await supabase.from("absences").insert({
    child_id: req.childId,
    reported_by: req.parentId,
    first_day: form.from,
    last_day: form.until,
    reason: form.reason,
    note: form.note,
  });
  if (notSaved) {
    throw notSaved;
  }
  const { data: latest, error: notRead } = await supabase
    .from("absences")
    .select("first_day, last_day, reason")
    .eq("child_id", req.childId)
    .order("first_day", { ascending: false })
    .limit(5);
  if (notRead) {
    console.error("last absences not read:", notRead.code);
  }
  res.status(201).json({ reported: true, latest: notRead ? null : latest });
});

const pickUpForm = z.object({
  day: z.iso.date(),
  person: z.string().trim().min(2).max(80),
  phone: z.string().trim().min(6).max(30),
});

/** Somebody else picks the child up on one day. */
app.put("/children/:childId/pick-up", parentOnly, ownChild, async (req, res) => {
  const form = pickUpForm.parse(req.body);
  await supabase
    .from("pick_ups")
    .upsert(
      {
        child_id: req.childId,
        day: form.day,
        person: form.person,
        phone: form.phone,
        allowed_by: req.parentId,
      },
      { onConflict: "child_id,day" },
    )
    .throwOnError();
  res.status(204).end();
});

app.use((_req, res) => {
  res.status(404).json({ problem: "not found" });
});

app.use((error, req, res, next) => {
  if (res.headersSent) {
    return next(error);
  }
  if (error instanceof z.ZodError) {
    return res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path[0]) });
  }
  if (error.status >= 400 && error.status < 500) {
    return res.status(error.status).json({ problem: "request" });
  }
  console.error("request failed:", req.method, req.route?.path, error.code ?? error.name);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.once("SIGTERM", () => {
  setTimeout(() => process.exit(1), 20_000).unref();
  server.close(() => process.exit(0));
});
