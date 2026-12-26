/**
 * The box office of the Hayloft, a theatre with 140 seats. The browser signs in with Supabase and
 * sends its token along. This server changes shows, staff and payments with the secret key.
 */
import { serve } from "@hono/node-server";
import { createClient } from "@supabase/supabase-js";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_SECRET_KEY: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8787),
  })
  .parse(process.env);

const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000 });

const ROLES = ["usher", "box office", "manager"] as const;

type Person = { id: string; role: (typeof ROLES)[number]; level: string };
type Env = { Variables: { person: Person } };

/** Everybody who works at the theatre, by the token of the request and the list of the staff. */
const staff = createMiddleware<Env>(async (c, next) => {
  const token = c.req.header("authorization")?.match(/^Bearer (\S+)$/)?.[1];
  const { data } = token ? await supabase.auth.getClaims(token) : { data: null };
  if (!data) throw new HTTPException(401, { message: "Please sign in." });
  const { data: entry, error } = await supabase
    .from("staff")
    .select("role")
    .eq("user_id", data.claims.sub)
    .maybeSingle<{ role: Person["role"] }>();
  if (error) throw error;
  if (!entry) throw new HTTPException(403, { message: "Only for the staff of the theatre." });
  c.set("person", { id: data.claims.sub, role: entry.role, level: data.claims.aal });
  await next();
});

const manager = createMiddleware<Env>(async (c, next) => {
  if (c.get("person").role !== "manager") {
    throw new HTTPException(403, { message: "Only for managers." });
  }
  await next();
});

/** The page sends people who get this answer to the field for the code from their phone. */
const withCode = createMiddleware<Env>(async (c, next) => {
  if (c.get("person").level !== "aal2") {
    return c.json({ message: "Please enter the code from your phone.", next: "/code" }, 403);
  }
  await next();
});

async function bodyOf<T extends z.ZodType>(request: Request, shape: T): Promise<z.output<T>> {
  const body = shape.safeParse(await request.json().catch(() => null));
  if (!body.success) throw new HTTPException(422, { message: z.prettifyError(body.error) });
  return body.data;
}

const id = z.uuid();
function idOf(text: string): string {
  if (!id.safeParse(text).success) throw new HTTPException(404, { message: "Not found." });
  return text;
}

const app = new Hono<Env>().basePath("/api");
app.use(bodyLimit({ maxSize: 32 * 1024 }));
app.use(staff);

// The name on the rota is each person's own business.
const nameForm = z.object({ name: z.string().trim().min(2).max(80) });

app.put("/me/name", async (c) => {
  const { name } = await bodyOf(c.req.raw, nameForm);
  const { error } = await supabase
    .from("staff")
    .update({ name })
    .eq("user_id", c.get("person").id);
  if (error) throw error;
  return c.body(null, 204);
});

app.get("/shows", async (c) => {
  const { data, error } = await supabase
    .from("shows")
    .select("id, title, starts_at, seats_sold")
    .gte("starts_at", new Date().toISOString())
    .order("starts_at")
    .limit(100);
  if (error) throw error;
  return c.json(data);
});

const roleForm = z.object({ role: z.enum(ROLES) });

app.put("/staff/:id/role", manager, withCode, async (c) => {
  const person = idOf(c.req.param("id"));
  if (person === c.get("person").id) {
    throw new HTTPException(409, { message: "Another manager has to change your role." });
  }
  const { role } = await bodyOf(c.req.raw, roleForm);
  const { data, error } = await supabase
    .from("staff")
    .update({ role, role_given_by: c.get("person").id })
    .eq("user_id", person)
    .select("user_id");
  if (error) throw error;
  if (data.length === 0) throw new HTTPException(404, { message: "Not found." });
  return c.body(null, 204);
});

type Ticket = { id: string; payment_intent: string; price_cents: number; refunded_at: string | null };

app.post("/tickets/:id/refund", manager, withCode, async (c) => {
  const { data: ticket, error } = await supabase
    .from("tickets")
    .select("id, payment_intent, price_cents, refunded_at")
    .eq("id", idOf(c.req.param("id")))
    .maybeSingle<Ticket>();
  if (error) throw error;
  if (!ticket) throw new HTTPException(404, { message: "Not found." });
  if (ticket.refunded_at) return c.body(null, 204);

  // The key makes a second click, or a second try after a lost answer, the same refund.
  await stripe.refunds.create(
    { payment_intent: ticket.payment_intent, amount: ticket.price_cents },
    { idempotencyKey: `ticket-${ticket.id}` },
  );
  const { error: unsaved } = await supabase
    .from("tickets")
    .update({ refunded_at: new Date().toISOString(), refunded_by: c.get("person").id })
    .eq("id", ticket.id);
  if (unsaved) throw unsaved;
  return c.body(null, 204);
});

app.onError((error, c) => {
  if (error instanceof HTTPException) return c.json({ message: error.message }, error.status);
  console.error(c.req.method, c.req.path, error);
  return c.json({ message: "Something went wrong. Please try again." }, 500);
});

serve({ fetch: app.fetch, port: settings.PORT });
