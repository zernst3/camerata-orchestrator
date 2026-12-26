import { createHash, timingSafeEqual } from "node:crypto";

import { serve } from "@hono/node-server";
import { and, asc, eq, isNull } from "drizzle-orm";
import { drizzle } from "drizzle-orm/node-postgres";
import { Hono, type Context, type Next } from "hono";
import { bodyLimit } from "hono/body-limit";
import { HTTPException } from "hono/http-exception";
import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

import { BIKE_STATES, bikes, rentals, type BikeState } from "./schema.js";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    SHOP_ORIGIN: z.url(),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
    WORKSHOP_TOKEN: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const db = drizzle(pool);
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });
const app = new Hono();

/** What the board in the workshop says about a bike, and in which column it hangs. */
const BOARD: Record<BikeState, { column: number; label: string }> = {
  available: { column: 1, label: "In the yard" },
  rented: { column: 2, label: "With a customer" },
  "in-repair": { column: 3, label: "On the stand" },
  retired: { column: 4, label: "Sold or scrapped" },
};

const sha256 = (text: string) => createHash("sha256").update(text).digest();

async function workshopOnly(c: Context, next: Next) {
  const given = sha256(c.req.header("authorization") ?? "");
  if (!timingSafeEqual(given, sha256(`Bearer ${settings.WORKSHOP_TOKEN}`))) {
    throw new HTTPException(401, { message: "workshop-only" });
  }
  await next();
}

function idIn(c: Context): string {
  const id = z.uuid().safeParse(c.req.param("id"));
  if (!id.success) throw new HTTPException(404, { message: "not-found" });
  return id.data;
}

app.use(bodyLimit({ maxSize: 100_000 }));
app.get("/healthz", (c) => c.json({ status: "ok" }));

app.get("/bikes", async (c) => {
  const found = await db
    .select({ id: bikes.id, model: bikes.model, size: bikes.size, price: bikes.dayPriceCents })
    .from(bikes)
    .where(eq(bikes.state, "available"))
    .orderBy(asc(bikes.dayPriceCents))
    .limit(100);
  return c.json({ bikes: found });
});

const rentalForm = z.object({ email: z.email().max(254), days: z.number().int().min(1).max(14) });

/** Holds the bike for half an hour, in which the customer pays on Stripe's page. */
app.post("/bikes/:id/rentals", async (c) => {
  const id = idIn(c);
  const form = rentalForm.safeParse(await c.req.json().catch(() => undefined));
  if (!form.success) throw new HTTPException(400, { message: "form" });
  const { email, days } = form.data;

  const held = await db.transaction(async (tx) => {
    const [bike] = await tx
      .update(bikes)
      .set({ state: "rented" })
      .where(and(eq(bikes.id, id), eq(bikes.state, "available")))
      .returning();
    if (!bike) throw new HTTPException(409, { message: "bike-taken" });
    const [rental] = await tx
      .insert(rentals)
      .values({ bikeId: bike.id, email, days, priceCents: bike.dayPriceCents * days })
      .returning();
    if (!rental) throw new Error("the rental was not stored");
    return { rental, model: bike.model };
  });

  try {
    const checkout = await stripe.checkout.sessions.create(
      {
        mode: "payment",
        customer_email: email,
        client_reference_id: held.rental.id,
        expires_at: Math.floor(Date.now() / 1000) + 31 * 60,
        line_items: [
          {
            quantity: 1,
            price_data: {
              currency: "gbp",
              unit_amount: held.rental.priceCents,
              product_data: { name: `${held.model}, ${days} days` },
            },
          },
        ],
        success_url: `${settings.SHOP_ORIGIN}/thanks`,
        cancel_url: `${settings.SHOP_ORIGIN}/bikes`,
      },
      { idempotencyKey: `rental-${held.rental.id}` },
    );
    await db
      .update(rentals)
      .set({ checkoutId: checkout.id, paymentStatus: checkout.payment_status })
      .where(eq(rentals.id, held.rental.id));
    return c.json({ payAt: checkout.url }, 201);
  } catch (error) {
    await giveBack(held.rental.id);
    throw error;
  }
});

/** Ends a rental and puts its bike back into the yard, once. */
async function giveBack(rentalId: string): Promise<void> {
  await db.transaction(async (tx) => {
    const [ended] = await tx
      .update(rentals)
      .set({ endedAt: new Date() })
      .where(and(eq(rentals.id, rentalId), isNull(rentals.endedAt)))
      .returning({ bikeId: rentals.bikeId });
    if (!ended) return;
    await tx
      .update(bikes)
      .set({ state: "available" })
      .where(and(eq(bikes.id, ended.bikeId), eq(bikes.state, "rented")));
  });
}

app.post("/stripe/events", async (c) => {
  let event: Stripe.Event;
  try {
    event = await stripe.webhooks.constructEventAsync(
      await c.req.text(),
      c.req.header("stripe-signature") ?? "",
      settings.STRIPE_WEBHOOK_SECRET,
    );
  } catch {
    throw new HTTPException(400, { message: "signature" });
  }
  if (event.type === "checkout.session.completed" || event.type === "checkout.session.expired") {
    const { client_reference_id: rentalId, payment_status: paymentStatus } = event.data.object;
    if (rentalId) {
      await db.update(rentals).set({ paymentStatus }).where(eq(rentals.id, rentalId));
      if (event.type === "checkout.session.expired") await giveBack(rentalId);
    }
  }
  return c.json({ received: true });
});

/** The board on the wall of the workshop, with the open rental that a return ends. */
app.get("/workshop/board", workshopOnly, async (c) => {
  const found = await db
    .select({
      id: bikes.id,
      frameNumber: bikes.frameNumber,
      state: bikes.state,
      rentalId: rentals.id,
    })
    .from(bikes)
    .leftJoin(rentals, and(eq(rentals.bikeId, bikes.id), isNull(rentals.endedAt)))
    .orderBy(asc(bikes.frameNumber))
    .limit(2000);
  return c.json({ bikes: found.map((bike) => ({ ...bike, ...BOARD[bike.state] })) });
});

const stateForm = z.object({ state: z.enum(BIKE_STATES).exclude(["rented"]) });

/** The workshop moves a bike on the board. A bike that is with a customer stays where it is. */
app.put("/workshop/bikes/:id/state", workshopOnly, async (c) => {
  const id = idIn(c);
  const form = stateForm.safeParse(await c.req.json().catch(() => undefined));
  if (!form.success) throw new HTTPException(400, { message: "form" });
  const moved = await db.transaction(async (tx) => {
    const [bike] = await tx.select().from(bikes).where(eq(bikes.id, id)).for("update");
    if (!bike || bike.state === "rented") return false;
    await tx.update(bikes).set({ state: form.data.state }).where(eq(bikes.id, id));
    return true;
  });
  if (!moved) throw new HTTPException(409, { message: "with-a-customer" });
  return c.body(null, 204);
});

app.post("/workshop/rentals/:id/return", workshopOnly, async (c) => {
  await giveBack(idIn(c));
  return c.body(null, 204);
});

app.onError((error, c) => {
  if (error instanceof HTTPException) return c.json({ problem: error.message }, error.status);
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => void pool.end());
});
