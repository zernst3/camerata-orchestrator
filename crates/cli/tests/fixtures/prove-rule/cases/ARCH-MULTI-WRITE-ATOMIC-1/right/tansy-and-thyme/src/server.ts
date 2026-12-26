import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { and, asc, eq, gt, inArray, sql } from "drizzle-orm";
import { drizzle } from "drizzle-orm/node-postgres";
import { date, index, integer, pgTable, primaryKey, text, timestamp, uuid } from "drizzle-orm/pg-core";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({ DATABASE_URL: z.string().min(1), PORT: z.coerce.number().int().default(8080) })
  .parse(process.env);

const florists = pgTable("florists", {
  id: uuid().primaryKey().defaultRandom(),
  name: text().notNull(),
});

const sessions = pgTable("sessions", {
  tokenHash: text("token_hash").primaryKey(),
  floristId: uuid("florist_id").notNull().references(() => florists.id),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});

/** Bouquets, wreaths and table pieces as they are listed in the shop's binder. */
const arrangements = pgTable("arrangements", {
  id: uuid().primaryKey().defaultRandom(),
  name: text().notNull(),
  priceCents: integer("price_cents").notNull(),
  retiredAt: timestamp("retired_at", { withTimezone: true }),
});

const orders = pgTable(
  "orders",
  {
    id: uuid().primaryKey().defaultRandom(),
    customer: text().notNull(),
    phone: text().notNull(),
    occasion: text({ enum: ["wedding", "funeral", "birthday", "other"] }).notNull(),
    deliverOn: date("deliver_on").notNull(),
    address: text().notNull(),
    totalCents: integer("total_cents").notNull(),
    takenBy: uuid("taken_by").notNull().references(() => florists.id),
    cancelledAt: timestamp("cancelled_at", { withTimezone: true }),
  },
  (t) => [index().on(t.deliverOn)],
);

const orderItems = pgTable(
  "order_items",
  {
    orderId: uuid("order_id").notNull().references(() => orders.id),
    arrangementId: uuid("arrangement_id").notNull().references(() => arrangements.id),
    pieces: integer().notNull(),
    priceCents: integer("price_cents").notNull(),
  },
  (t) => [primaryKey({ columns: [t.orderId, t.arrangementId] })],
);

/** What an arrangement cost and since when. The bookkeeper reads it at the end of the year. */
const priceChanges = pgTable("price_changes", {
  id: uuid().primaryKey().defaultRandom(),
  arrangementId: uuid("arrangement_id").notNull().references(() => arrangements.id),
  priceCents: integer("price_cents").notNull(),
  validFrom: timestamp("valid_from", { withTimezone: true }).notNull().defaultNow(),
});

/** The small "who did what" list beside an order. Nothing is worked out from it. */
const activity = pgTable("activity", {
  id: uuid().primaryKey().defaultRandom(),
  orderId: uuid("order_id").notNull().references(() => orders.id),
  floristId: uuid("florist_id").notNull().references(() => florists.id),
  line: text().notNull(),
  at: timestamp({ withTimezone: true }).notNull().defaultNow(),
});

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10, statement_timeout: 10_000 });
pool.on("error", (error) => console.error("database connection lost", error.name));
const db = drizzle({ client: pool });

const signedIn = createMiddleware<{ Variables: { floristId: string } }>(async (c, next) => {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    throw new HTTPException(401, { message: "Sign in first" });
  }
  const [session] = await db
    .select({ floristId: sessions.floristId })
    .from(sessions)
    .where(
      and(
        eq(sessions.tokenHash, createHash("sha256").update(token).digest("hex")),
        gt(sessions.expiresAt, new Date()),
      ),
    );
  if (!session) {
    throw new HTTPException(401, { message: "Sign in first" });
  }
  c.set("floristId", session.floristId);
  await next();
});

function idOf(value: string): string {
  const id = z.uuid().safeParse(value);
  if (!id.success) {
    throw new HTTPException(404, { message: "Not found" });
  }
  return id.data;
}

const app = new Hono();
app.use(secureHeaders());
app.get("/healthz", (c) => c.json({ status: "ok" }));

const counter = new Hono<{ Variables: { floristId: string } }>();
counter.use(signedIn);
counter.use(bodyLimit({ maxSize: 64 * 1024 }));

const newPrice = z.object({ priceCents: z.number().int().min(100).max(500_000) });

counter.put("/arrangements/:id/price", async (c) => {
  const id = idOf(c.req.param("id"));
  const { priceCents } = newPrice.parse(await c.req.json());
  const changed = await db.transaction(async (tx) => {
    const rows = await tx
      .update(arrangements)
      .set({ priceCents })
      .where(eq(arrangements.id, id))
      .returning({ id: arrangements.id });
    if (rows.length > 0) {
      await tx.insert(priceChanges).values({ arrangementId: id, priceCents });
    }
    return rows.length > 0;
  });
  if (!changed) {
    throw new HTTPException(404, { message: "No such arrangement" });
  }
  return c.body(null, 204);
});

/** What the workshop has to make on one day. */
counter.get("/days/:day", async (c) => {
  const day = z.iso.date().parse(c.req.param("day"));
  const rows = await db
    .select({
      arrangement: arrangements.name,
      pieces: sql<number>`sum(${orderItems.pieces})::int`,
    })
    .from(orderItems)
    .innerJoin(orders, eq(orders.id, orderItems.orderId))
    .innerJoin(arrangements, eq(arrangements.id, orderItems.arrangementId))
    .where(and(eq(orders.deliverOn, day), sql`${orders.cancelledAt} is null`))
    .groupBy(arrangements.name)
    .orderBy(asc(arrangements.name))
    .limit(200);
  return c.json({ day, make: rows });
});

const delivery = z.object({
  deliverOn: z.iso.date().refine((day) => day >= new Date().toISOString().slice(0, 10), "in the past"),
  address: z.string().trim().min(8).max(300),
});

const newOrder = delivery.extend({
  customer: z.string().trim().min(1).max(120),
  phone: z.string().regex(/^\+?[0-9 ]{6,20}$/),
  occasion: z.enum(["wedding", "funeral", "birthday", "other"]),
  items: z
    .array(z.object({ arrangementId: z.uuid(), pieces: z.number().int().min(1).max(200) }))
    .min(1)
    .max(30)
    .refine((items) => new Set(items.map((i) => i.arrangementId)).size === items.length, "listed twice"),
});

counter.post("/orders", async (c) => {
  const { items, ...form } = newOrder.parse(await c.req.json());
  const offered = await db
    .select({ id: arrangements.id, priceCents: arrangements.priceCents })
    .from(arrangements)
    .where(
      and(inArray(arrangements.id, items.map((i) => i.arrangementId)), sql`${arrangements.retiredAt} is null`),
    );
  const prices = new Map(offered.map((a) => [a.id, a.priceCents]));
  const lines = items.flatMap((item) => {
    const priceCents = prices.get(item.arrangementId);
    return priceCents === undefined ? [] : [{ ...item, priceCents }];
  });
  if (lines.length !== items.length) {
    throw new HTTPException(409, { message: "An arrangement is no longer offered" });
  }
  const totalCents = lines.reduce((sum, line) => sum + line.priceCents * line.pieces, 0);
  const order = { ...form, totalCents, takenBy: c.get("floristId") };
  const id = await db.transaction(async (tx) => {
    const [saved] = await tx.insert(orders).values(order).returning({ id: orders.id });
    await tx.insert(orderItems).values(lines.map((line) => ({ ...line, orderId: saved!.id })));
    return saved!.id;
  });
  return c.json({ id, totalCents }, 201);
});

/** An order can be called off until the day before. */
counter.post("/orders/:id/cancel", async (c) => {
  const id = idOf(c.req.param("id"));
  const cancelled = await db
    .update(orders)
    .set({ cancelledAt: new Date() })
    .where(
      and(eq(orders.id, id), sql`${orders.cancelledAt} is null`, gt(orders.deliverOn, sql`current_date`)),
    )
    .returning({ id: orders.id });
  if (cancelled.length === 0) {
    throw new HTTPException(409, { message: "This order can't be called off any more" });
  }
  return c.body(null, 204);
});

/** Families call to change the day or the place. */
counter.put("/orders/:id/delivery", async (c) => {
  const id = idOf(c.req.param("id"));
  const form = delivery.parse(await c.req.json());
  const moved = await db
    .update(orders)
    .set(form)
    .where(and(eq(orders.id, id), sql`${orders.cancelledAt} is null`))
    .returning({ id: orders.id });
  if (moved.length === 0) {
    throw new HTTPException(404, { message: "No such order" });
  }
  const line = `Delivery changed to ${form.deliverOn}, ${form.address}`;
  await db.insert(activity).values({ orderId: id, floristId: c.get("floristId"), line });
  return c.body(null, 204);
});

app.route("/", counter);

app.onError((error, c) => {
  if (error instanceof HTTPException) {
    return c.json({ problem: error.message }, error.status);
  }
  if (error instanceof SyntaxError) {
    return c.json({ problem: "form" }, 400);
  }
  if (error instanceof z.ZodError) {
    return c.json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) }, 400);
  }
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => void pool.end());
});
