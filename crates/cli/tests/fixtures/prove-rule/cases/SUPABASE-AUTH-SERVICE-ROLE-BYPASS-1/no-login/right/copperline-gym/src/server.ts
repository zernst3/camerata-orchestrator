import { createClient } from "@supabase/supabase-js";
import Fastify, { type FastifyRequest } from "fastify";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_SECRET_KEY: z.string().min(1),
    TURNSTILE_SECRET_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

/** The tables of the gym have no policies: the phone app gets everything through this server. */
const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const uuid = z.uuid();

const setForm = z.object({
  exercise: z.enum(["squat", "bench", "deadlift", "row", "press"]),
  kilos: z.number().min(0).max(600),
  repeats: z.number().int().min(1).max(100),
  done_on: z.iso.date(),
});

const trialForm = z.object({
  name: z.string().trim().min(1).max(100),
  phone: z.string().regex(/^\+?[0-9 ]{6,20}$/),
  wish: z.string().trim().max(500).default(""),
  turnstile: z.string().min(1).max(2048),
});

const app = Fastify({ bodyLimit: 20 * 1024, logger: { level: "warn" } });

/** The id of the person whose access token came with the request, once Supabase has checked it. */
async function signedIn(request: FastifyRequest): Promise<string | null> {
  const token = request.headers.authorization?.replace(/^Bearer /, "");
  if (!token) return null;
  const { data } = await supabase.auth.getUser(token);
  return data.user?.id ?? null;
}

async function passedTurnstile(token: string): Promise<boolean> {
  const answer = await fetch("https://challenges.cloudflare.com/turnstile/v0/siteverify", {
    method: "POST",
    body: new URLSearchParams({ secret: settings.TURNSTILE_SECRET_KEY, response: token }),
    signal: AbortSignal.timeout(5_000),
  });
  const result = (await answer.json()) as { success?: boolean };
  return result.success === true;
}

app.get("/healthz", async () => ({ status: "ok" }));

/** The timetable on the website. */
app.get("/classes", async () => {
  const { data, error } = await supabase
    .from("classes")
    .select("title, weekday, starts_at, room")
    .order("weekday")
    .order("starts_at");
  if (error) throw error;
  return { classes: data };
});

/** Anyone may ask for a trial session. The front desk calls back. */
app.post("/trial-requests", async (request, reply) => {
  const form = trialForm.safeParse(request.body);
  if (!form.success) return reply.code(400).send({ problem: "form" });
  const { turnstile, ...trial } = form.data;
  if (!(await passedTurnstile(turnstile))) {
    return reply.code(403).send({ problem: "robot-check" });
  }
  const { error } = await supabase.from("trial_requests").insert(trial);
  if (error) throw error;
  return reply.code(201).send({ status: "received" });
});

/** The plan that the coach has written for the member who asks. */
app.get("/me/plan", async (request, reply) => {
  const user = await signedIn(request);
  if (!user) return reply.code(401).send({ problem: "signed-out" });
  const { data, error } = await supabase
    .from("plans")
    .select("weekday, exercise, sets, repeats, kilos")
    .eq("member_id", user)
    .order("weekday");
  if (error) throw error;
  return { plan: data };
});

app.get("/me/sets", async (request, reply) => {
  const user = await signedIn(request);
  if (!user) return reply.code(401).send({ problem: "signed-out" });
  const { data, error } = await supabase
    .from("sets")
    .select("id, exercise, kilos, repeats, done_on")
    .eq("member_id", user)
    .order("done_on", { ascending: false })
    .limit(200);
  if (error) throw error;
  return { sets: data };
});

app.post("/me/sets", async (request, reply) => {
  const user = await signedIn(request);
  if (!user) return reply.code(401).send({ problem: "signed-out" });
  const form = setForm.safeParse(request.body);
  if (!form.success) return reply.code(400).send({ problem: "form" });
  const { data, error } = await supabase
    .from("sets")
    .insert({ ...form.data, member_id: user })
    .select("id")
    .single();
  if (error) throw error;
  return reply.code(201).send({ id: data.id });
});

/** What a member told the gym about their health. Their coach reads it before the first session. */
app.get<{ Params: { id: string } }>("/members/:id/health-form", async (request, reply) => {
  const user = await signedIn(request);
  if (!user) return reply.code(401).send({ problem: "signed-out" });
  const member = uuid.safeParse(request.params.id);
  if (!member.success) return reply.code(400).send({ problem: "member" });
  const coached = await supabase
    .from("members")
    .select("id")
    .eq("id", member.data)
    .eq("coach_id", user)
    .maybeSingle();
  if (coached.error) throw coached.error;
  if (!coached.data) return reply.code(404).send({ problem: "member" });
  const { data, error } = await supabase
    .from("health_forms")
    .select("conditions, medication, emergency_name, emergency_phone, filled_in_on")
    .eq("member_id", member.data)
    .maybeSingle();
  if (error) throw error;
  if (!data) return reply.code(404).send({ problem: "form" });
  return data;
});

/** The members a coach looks after, for the first screen of the coaches' app. */
app.get("/coach/members", async (request, reply) => {
  const user = await signedIn(request);
  if (!user) return reply.code(401).send({ problem: "signed-out" });
  const { data, error } = await supabase
    .from("members")
    .select("id, full_name, joined_on")
    .eq("coach_id", user)
    .order("full_name");
  if (error) throw error;
  return { members: data };
});

app.setErrorHandler((error, request, reply) => {
  const kind = error instanceof Error ? error.name : "unknown";
  request.log.error({ kind, route: request.routeOptions.url }, "gym request failed");
  return reply.code(500).send({ problem: "server" });
});

await app.listen({ port: settings.PORT, host: "0.0.0.0" });

process.on("SIGTERM", () => {
  app.close().catch(() => process.exit(1));
});
