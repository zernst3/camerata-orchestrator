/**
 * The packing room of Cloverstone, a cheese shop with a club. The website takes the orders, the
 * payments and new club members. Here the team packs what was paid, and Stripe reports what
 * changes later.
 */
import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10, statement_timeout: 10_000 });
pool.on("error", (error) => console.error("database connection lost", error.name));
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });

type Team = { Variables: { memberId: string } };

const signedIn = createMiddleware<Team>(async (c, next) => {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    throw new HTTPException(401, { message: "signed-out" });
  }
  const found = await pool.query<{ member_id: string }>(
    "SELECT member_id FROM team_sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(token).digest("hex")],
  );
  const session = found.rows[0];
  if (!session) {
    throw new HTTPException(401, { message: "signed-out" });
  }
  c.set("memberId", session.member_id);
  await next();
});

function idOf(value: string): string {
  const id = z.uuid().safeParse(value);
  if (!id.success) {
    throw new HTTPException(404, { message: "not-found" });
  }
  return id.data;
}

const app = new Hono();
app.use(secureHeaders());
app.use(bodyLimit({ maxSize: 1024 * 1024 }));
app.get("/healthz", (c) => c.json({ status: "ok" }));

/** The word beside a member's name. The website makes the order for a club box from each paid invoice. */
async function saveMembership(subscription: Stripe.Subscription) {
  await pool.query("UPDATE club_members SET status = $2, status_at = now() WHERE subscription = $1", [
    subscription.id,
    subscription.status,
  ]);
}

/** The office gives money back in Stripe. A refunded order isn't sent any more. */
async function saveRefund(chargeId: string) {
  const charge = await stripe.charges.retrieve(chargeId);
  if (charge.refunded && typeof charge.payment_intent === "string") {
    await pool.query(
      `UPDATE orders SET status = 'refunded'
        WHERE payment_intent = $1 AND status IN ('paid', 'packed', 'sent')`,
      [charge.payment_intent],
    );
  }
}

app.post("/hooks/stripe", async (c) => {
  let event: Stripe.Event;
  try {
    const signature = c.req.header("stripe-signature") ?? "";
    const body = await c.req.text();
    event = stripe.webhooks.constructEvent(body, signature, settings.STRIPE_WEBHOOK_SECRET);
  } catch {
    return c.json({ problem: "signature" }, 400);
  }
  switch (event.type) {
    case "customer.subscription.updated":
    case "customer.subscription.deleted":
      await saveMembership(await stripe.subscriptions.retrieve(event.data.object.id));
      break;
    case "charge.refunded":
      await saveRefund(event.data.object.id);
      break;
  }
  return c.json({ received: true });
});

const team = new Hono<Team>();
team.use(signedIn);

/** Who is in the club and what they like, for the talk at the counter. */
team.get("/club/members", async (c) => {
  const after = z.uuid().optional().parse(c.req.query("after"));
  const members = await pool.query<{ id: string; name: string; likes: string; status: string }>(
    `SELECT id, name, likes, status FROM club_members
      WHERE $1::uuid IS NULL OR id > $1 ORDER BY id LIMIT 200`,
    [after ?? null],
  );
  return c.json({ members: members.rows, next: members.rows.at(-1)?.id ?? null });
});

/** What the shop is thinking of selling. The board hangs in the kitchen. */
const tastingForm = z.object({
  stage: z.enum(["idea", "ordered-a-piece", "tasted", "for-the-list", "not-for-us"]),
  remark: z.string().trim().max(500).default(""),
});

team.patch("/tastings/:id", async (c) => {
  const form = tastingForm.parse(await c.req.json());
  const saved = await pool.query("UPDATE tastings SET stage = $2, remark = $3 WHERE id = $1", [
    idOf(c.req.param("id")),
    form.stage,
    form.remark,
  ]);
  if (saved.rowCount === 0) {
    throw new HTTPException(404, { message: "not-found" });
  }
  return c.body(null, 204);
});

const orderList = z.object({
  status: z.enum(["paid", "packed", "sent", "refunded"]).default("paid"),
  page: z.coerce.number().int().min(1).max(500).default(1),
});

team.get("/orders", async (c) => {
  const { status, page } = orderList.parse(c.req.query());
  const orders = await pool.query(
    `SELECT o.id, o.placed_at, o.address, o.parcel,
            (SELECT json_agg(json_build_object('cheese', ch.name, 'grams', i.grams) ORDER BY ch.name)
               FROM order_items i JOIN cheeses ch ON ch.id = i.cheese_id
              WHERE i.order_id = o.id) AS items
       FROM orders o WHERE o.status = $1
      ORDER BY o.placed_at, o.id LIMIT 50 OFFSET $2`,
    [status, (page - 1) * 50],
  );
  return c.json({ orders: orders.rows, page });
});

/** The tablet at the packing table moves an order along, or back when something was forgotten. */
const cameFrom = { paid: ["packed"], packed: ["paid"], sent: ["packed"] };
const moveForm = z.object({ to: z.enum(["paid", "packed", "sent"]) });

team.patch("/orders/:id/status", async (c) => {
  const { to } = moveForm.parse(await c.req.json());
  const moved = await pool.query(
    "UPDATE orders SET status = $2, moved_by = $3, moved_at = now() WHERE id = $1 AND status = ANY($4)",
    [idOf(c.req.param("id")), to, c.get("memberId"), cameFrom[to]],
  );
  if (moved.rowCount === 0) {
    throw new HTTPException(409, { message: "order" });
  }
  return c.body(null, 204);
});

const parcelForm = z.object({ parcel: z.string().regex(/^[A-Z0-9]{8,30}$/) });

team.put("/orders/:id/parcel", async (c) => {
  const { parcel } = parcelForm.parse(await c.req.json());
  const saved = await pool.query("UPDATE orders SET parcel = $2 WHERE id = $1", [
    idOf(c.req.param("id")),
    parcel,
  ]);
  if (saved.rowCount === 0) {
    throw new HTTPException(404, { message: "not-found" });
  }
  return c.body(null, 204);
});

app.route("/", team);

app.onError((error, c) => {
  if (error instanceof HTTPException) {
    return c.json({ problem: error.message }, error.status);
  }
  if (error instanceof SyntaxError || error instanceof z.ZodError) {
    return c.json({ problem: "form" }, 400);
  }
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => void pool.end());
});
