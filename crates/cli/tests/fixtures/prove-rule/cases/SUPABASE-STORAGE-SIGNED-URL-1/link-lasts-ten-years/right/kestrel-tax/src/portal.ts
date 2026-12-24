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
    PORT: z.coerce.number().int().default(8787),
  })
  .parse(process.env);

/** Clients and accountants have no rights of their own in the database: the portal checks them. */
const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const MEGABYTE = 1024 * 1024;
const LETTER_LINK_SECONDS = 5 * 60;
const FORWARD_LINK_SECONDS = 7 * 24 * 60 * 60;

const uuid = z.uuid();

const letterForm = z.object({
  client: uuid,
  title: z.string().trim().min(1).max(200),
  year: z.coerce.number().int().min(2000).max(2100),
  file: z
    .instanceof(File)
    .refine((file) => file.type === "application/pdf" && file.size <= 10 * MEGABYTE),
});

const questionForm = z.object({ text: z.string().trim().min(1).max(4000) });

/** The id of the person whose access token came with the request, once Supabase has checked it. */
async function signedIn(authorization: string | undefined): Promise<string> {
  const token = authorization?.replace(/^Bearer /, "");
  const { data } = token ? await supabase.auth.getUser(token) : { data: { user: null } };
  if (!data.user) throw new HTTPException(401, { message: "signed-out" });
  return data.user.id;
}

/** An accountant works only for the clients that the office has given to them. */
async function accountantOf(user: string, client: string): Promise<void> {
  const { data, error } = await supabase
    .from("clients")
    .select("id")
    .eq("id", client)
    .eq("accountant_id", user)
    .maybeSingle();
  if (error) throw error;
  if (!data) throw new HTTPException(404, { message: "client" });
}

async function ownLetter(id: string, client: string) {
  const letter = uuid.safeParse(id);
  if (!letter.success) throw new HTTPException(404, { message: "letter" });
  const { data, error } = await supabase
    .from("letters")
    .select("id, title, path")
    .eq("id", letter.data)
    .eq("client_id", client)
    .maybeSingle();
  if (error) throw error;
  if (!data) throw new HTTPException(404, { message: "letter" });
  return data;
}

const app = new Hono();

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** An accountant puts a tax assessment or a yearly statement into the portal. */
app.post("/letters", bodyLimit({ maxSize: 11 * MEGABYTE }), async (c) => {
  const user = await signedIn(c.req.header("authorization"));
  const form = letterForm.safeParse(await c.req.parseBody().catch(() => null));
  if (!form.success) throw new HTTPException(400, { message: "form" });
  const { client, title, year, file } = form.data;
  await accountantOf(user, client);
  const path = `${client}/${randomUUID()}.pdf`;
  const stored = await supabase.storage
    .from("letters")
    .upload(path, await file.arrayBuffer(), { contentType: "application/pdf" });
  if (stored.error) throw stored.error;
  const { data, error } = await supabase
    .from("letters")
    .insert({ client_id: client, title, year, path })
    .select("id")
    .single();
  if (error) throw error;
  return c.json({ id: data.id }, 201);
});

/** The client's start page: every letter so far, the newest year first. */
app.get("/letters", async (c) => {
  const client = await signedIn(c.req.header("authorization"));
  const { data, error } = await supabase
    .from("letters")
    .select("id, title, year")
    .eq("client_id", client)
    .order("year", { ascending: false })
    .limit(200);
  if (error) throw error;
  return c.json({ letters: data });
});

/** The page asks for this address when the client opens a letter. */
app.get("/letters/:id/link", async (c) => {
  const client = await signedIn(c.req.header("authorization"));
  const letter = await ownLetter(c.req.param("id"), client);
  const link = await supabase.storage
    .from("letters")
    .createSignedUrl(letter.path, LETTER_LINK_SECONDS);
  if (link.error) throw link.error;
  return c.json({ url: link.data.signedUrl });
});

/** What the client still has to send in, and until when. */
app.get("/deadlines", async (c) => {
  const client = await signedIn(c.req.header("authorization"));
  const { data, error } = await supabase
    .from("deadlines")
    .select("id, wanted, due_on")
    .eq("client_id", client)
    .is("received_at", null)
    .order("due_on");
  if (error) throw error;
  return c.json({ deadlines: data });
});

app.post("/questions", bodyLimit({ maxSize: 20 * 1024 }), async (c) => {
  const client = await signedIn(c.req.header("authorization"));
  const form = questionForm.safeParse(await c.req.json().catch(() => null));
  if (!form.success) throw new HTTPException(400, { message: "form" });
  const { error } = await supabase
    .from("questions")
    .insert({ client_id: client, text: form.data.text });
  if (error) throw error;
  return c.json({ status: "received" }, 201);
});

/** For a bank or a landlord who wants to see a letter: the client mails this address to them. */
app.post("/letters/:id/forward", async (c) => {
  const client = await signedIn(c.req.header("authorization"));
  const letter = await ownLetter(c.req.param("id"), client);
  const link = await supabase.storage
    .from("letters")
    .createSignedUrl(letter.path, FORWARD_LINK_SECONDS, { download: `${letter.title}.pdf` });
  if (link.error) throw link.error;
  return c.json({ url: link.data.signedUrl, days: 7 });
});

app.onError((error, c) => {
  if (error instanceof HTTPException) return c.json({ problem: error.message }, error.status);
  console.error("portal request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

serve({ fetch: app.fetch, port: settings.PORT });
