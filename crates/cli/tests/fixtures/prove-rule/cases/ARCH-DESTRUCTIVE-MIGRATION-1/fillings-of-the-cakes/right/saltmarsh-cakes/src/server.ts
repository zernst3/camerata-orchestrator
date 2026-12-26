import { createHash, timingSafeEqual } from "node:crypto";

import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyRequest } from "fastify";
import knex from "knex";
import { z } from "zod";

import config from "../knexfile.js";

const settings = z
  .object({
    BAKERY_TOKEN: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const db = knex(config);
const app = Fastify({ logger: true, trustProxy: "127.0.0.1", bodyLimit: 16 * 1024 });
await app.register(rateLimit, { max: 60, timeWindow: "1 minute" });

const FEWEST_DAYS_AHEAD = 3;

const orderForm = z.object({
  cakeId: z.uuid(),
  name: z.string().trim().min(1).max(120),
  phone: z.string().regex(/^\+\d{8,15}$/),
  collectOn: z.iso.date(),
  lettering: z.array(z.string().trim().min(1).max(30)).max(3).default([]),
});

function digest(text: string): Buffer {
  return createHash("sha256").update(text).digest();
}

function fromTheBakery(request: FastifyRequest): boolean {
  const token = (request.headers.authorization ?? "").replace(/^Bearer /, "");
  return timingSafeEqual(digest(token), digest(settings.BAKERY_TOKEN));
}

function daysFromToday(day: string): number {
  const today = new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/London" }).format(new Date());
  return Math.round((Date.parse(day) - Date.parse(today)) / 86_400_000);
}

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/cakes", async () => {
  const cakes = await db("cakes as c")
    .leftJoin("cake_layers as l", "l.cake_id", "c.id")
    .where("c.on_offer", true)
    .groupBy("c.id")
    .orderBy("c.name")
    .limit(100)
    .select("c.id", "c.name", "c.price_cents")
    .select(
      db.raw(
        "coalesce(array_agg(l.filling ORDER BY l.position) FILTER (WHERE l.filling IS NOT NULL), '{}') AS layers",
      ),
    );
  return { cakes };
});

app.post("/orders", async (request, reply) => {
  const form = orderForm.safeParse(request.body);
  if (!form.success) {
    return reply.code(400).send({ problem: "form" });
  }
  const daysAhead = daysFromToday(form.data.collectOn);
  if (daysAhead < FEWEST_DAYS_AHEAD) {
    return reply.code(409).send({ problem: "too-soon" });
  }
  const cake = await db("cakes").where({ id: form.data.cakeId, on_offer: true }).first("price_cents");
  if (!cake) {
    return reply.code(404).send({ problem: "no-such-cake" });
  }
  const id = await db.transaction(async (trx) => {
    const [order] = await trx("orders")
      .insert({
        cake_id: form.data.cakeId,
        customer_name: form.data.name,
        customer_phone: form.data.phone,
        collect_on: form.data.collectOn,
        days_ahead: daysAhead,
        price_cents: cake.price_cents,
      })
      .returning("id");
    if (form.data.lettering.length > 0) {
      await trx("order_letterings").insert(
        form.data.lettering.map((words, n) => ({ order_id: order.id, line: n + 1, words })),
      );
    }
    return order.id as string;
  });
  return reply.code(201).send({ id });
});

/** The list on the kitchen wall: what has to be ready on a day. */
app.get("/kitchen/:day", async (request, reply) => {
  if (!fromTheBakery(request)) {
    return reply.code(401).send({ problem: "bakery-only" });
  }
  const day = z.object({ day: z.iso.date() }).safeParse(request.params);
  if (!day.success) {
    return reply.code(404).send({ problem: "no-such-day" });
  }
  const orders = await db("orders as o")
    .join("cakes as c", "c.id", "o.cake_id")
    .leftJoin("order_letterings as w", "w.order_id", "o.id")
    .where("o.collect_on", day.data.day)
    .whereNull("o.collected_at")
    .groupBy("o.id", "c.name")
    .orderBy("o.ordered_at")
    .select("o.id", "o.customer_name", "o.days_ahead", "c.name as cake")
    .select(db.raw("string_agg(w.words, ' / ' ORDER BY w.line) AS lettering"));
  return { orders };
});

app.addHook("onClose", async () => {
  await db.destroy();
});

process.on("SIGTERM", () => {
  void app.close();
});

await app.listen({ host: "127.0.0.1", port: settings.PORT });
