import { randomUUID } from "node:crypto";

import { serve } from "@hono/node-server";
import { createClient } from "@supabase/supabase-js";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { HTTPException } from "hono/http-exception";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_SECRET_KEY: z.string().min(1),
    TURNSTILE_SECRET_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8787),
  })
  .parse(process.env);

const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const EXTENSIONS = { "image/jpeg": "jpg", "image/png": "png", "image/heic": "heic" } as const;
const photoType = z.enum(["image/jpeg", "image/png", "image/heic"]);

const reportForm = z.object({
  street: z.string().trim().min(2).max(120),
  kind: z.enum(["pothole", "lamp", "sign", "drain"]),
  details: z.string().trim().max(1000).default(""),
  photos: z.array(photoType).max(3).default([]),
  turnstile: z.string().min(1).max(2048),
});

const repairForm = z.object({ photo: photoType });
const paperForm = z.object({ title: z.string().trim().min(1).max(200) });

async function passedTurnstile(token: string): Promise<boolean> {
  const answer = await fetch("https://challenges.cloudflare.com/turnstile/v0/siteverify", {
    method: "POST",
    body: new URLSearchParams({ secret: settings.TURNSTILE_SECRET_KEY, response: token }),
    signal: AbortSignal.timeout(5_000),
  });
  const result = (await answer.json()) as { success?: boolean };
  return result.success === true;
}

/** The signed-in member of staff, who must have this part in the parish. */
async function staff(authorization: string | undefined, part: "crew" | "clerk"): Promise<string> {
  const token = authorization?.replace(/^Bearer /, "");
  const { data } = token ? await supabase.auth.getUser(token) : { data: { user: null } };
  if (!data.user) throw new HTTPException(401, { message: "signed-out" });
  const found = await supabase
    .from("staff")
    .select("user_id")
    .eq("user_id", data.user.id)
    .eq("part", part)
    .maybeSingle();
  if (found.error) throw found.error;
  if (!found.data) throw new HTTPException(403, { message: "staff-only" });
  return data.user.id;
}

/** An address to which the browser sends one file straight away. It is good for two hours. */
async function uploadTicket(bucket: string, path: string) {
  const { data, error } = await supabase.storage.from(bucket).createSignedUploadUrl(path);
  if (error) throw error;
  return { bucket, path: data.path, token: data.token };
}

async function photoTicket(
  bucket: "report-photos" | "crew-photos",
  reportId: string,
  type: z.infer<typeof photoType>,
) {
  const path = `${reportId}/${randomUUID()}.${EXTENSIONS[type]}`;
  const { error } = await supabase
    .from("report_files")
    .insert({ report_id: reportId, bucket, path });
  if (error) throw error;
  return uploadTicket(bucket, path);
}

const app = new Hono();

app.use(bodyLimit({ maxSize: 20 * 1024 }));

/** Residents need no account, only the check that they are no robot. */
app.post("/api/reports", async (c) => {
  const form = reportForm.safeParse(await c.req.json().catch(() => null));
  if (!form.success) throw new HTTPException(400, { message: "form" });
  const { turnstile, photos, ...report } = form.data;
  if (!(await passedTurnstile(turnstile))) throw new HTTPException(403, { message: "robot-check" });
  const { data, error } = await supabase.from("reports").insert(report).select("id").single();
  if (error) throw error;
  const uploads = await Promise.all(
    photos.map((type) => photoTicket("report-photos", data.id, type)),
  );
  return c.json({ id: data.id, uploads }, 201);
});

app.post("/api/reports/:id/repair", async (c) => {
  await staff(c.req.header("authorization"), "crew");
  const id = z.uuid().safeParse(c.req.param("id"));
  const form = repairForm.safeParse(await c.req.json().catch(() => null));
  if (!id.success || !form.success) throw new HTTPException(400, { message: "form" });
  const { data, error } = await supabase
    .from("reports")
    .update({ repaired_at: new Date().toISOString() })
    .eq("id", id.data)
    .is("repaired_at", null)
    .select("id")
    .maybeSingle();
  if (error) throw error;
  if (!data) throw new HTTPException(404, { message: "report" });
  return c.json({ uploads: [await photoTicket("crew-photos", data.id, form.data.photo)] });
});

app.post("/api/papers", async (c) => {
  const clerk = await staff(c.req.header("authorization"), "clerk");
  const form = paperForm.safeParse(await c.req.json().catch(() => null));
  if (!form.success) throw new HTTPException(400, { message: "form" });
  const path = randomUUID();
  const { error } = await supabase
    .from("committee_papers")
    .insert({ title: form.data.title, path, added_by: clerk });
  if (error) throw error;
  return c.json({ uploads: [await uploadTicket("committee-papers", path)] }, 201);
});

app.onError((error, c) => {
  if (error instanceof HTTPException) return c.json({ problem: error.message }, error.status);
  console.error("streets request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

serve({ fetch: app.fetch, port: settings.PORT });
