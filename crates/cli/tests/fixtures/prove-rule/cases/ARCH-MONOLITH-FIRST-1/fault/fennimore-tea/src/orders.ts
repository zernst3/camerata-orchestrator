import { createHash } from "node:crypto";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyRequest } from "fastify";
import { z } from "zod";

import { inTransaction, pool } from "./db.js";

const { PROXY_ADDRESS } = z.object({ PROXY_ADDRESS: z.string().min(1) }).parse(process.env);

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: PROXY_ADDRESS,
  bodyLimit: 32 * 1024,
});

await app.register(helmet);
await app.register(rateLimit, { max: 100, timeWindow: "1 minute" });

class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

type Cafe = { id: string; country: string };
type Tea = { id: string; bag_grams: number; bag_cents: number };

/** The café that is signed in. */
async function cafeOf(request: FastifyRequest): Promise<Cafe> {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  const { rows } = await pool.query<Cafe>(
    `SELECT c.id, c.country FROM sessions s JOIN cafes c ON c.id = s.cafe_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token ?? "").digest("hex")],
  );
  if (scheme !== "Bearer" || !rows[0]) {
    throw new Refusal(401, "signed-out");
  }
  return rows[0];
}

const newOrder = z.object({
  lines: z
    .array(z.object({ teaId: z.uuid(), bags: z.number().int().min(1).max(60) }))
    .min(1)
    .max(40),
});

const pageQuery = z.object({ page: z.coerce.number().int().min(1).max(500).default(1) });

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/teas", async () => {
  const { rows } = await pool.query(
    "SELECT id, name, bag_grams, bag_cents FROM teas WHERE on_sale ORDER BY name LIMIT 200",
  );
  return { teas: rows };
});

/** Cafés pay by invoice at the end of the month, so an order is final once it is saved. */
app.post("/orders", async (request, reply) => {
  const cafe = await cafeOf(request);
  const { lines } = newOrder.parse(request.body);
  const bags = new Map(lines.map((line) => [line.teaId, line.bags]));
  if (bags.size !== lines.length) {
    throw new Refusal(400, "tea-twice-in-the-order");
  }
  const { rows: teas } = await pool.query<Tea>(
    "SELECT id, bag_grams, bag_cents FROM teas WHERE on_sale AND id = ANY($1)",
    [[...bags.keys()]],
  );
  if (teas.length !== bags.size) {
    throw new Refusal(409, "tea-sold-out");
  }

  const sumOf = (value: (tea: Tea) => number) =>
    teas.reduce((sum, tea) => sum + value(tea) * (bags.get(tea.id) ?? 0), 0);
  const grams = sumOf((tea) => tea.bag_grams);
  const goods = sumOf((tea) => tea.bag_cents);
  const answer = await fetch("http://postage:8001/postage", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ grams, country: cafe.country }),
    signal: AbortSignal.timeout(3_000),
  });
  if (!answer.ok) throw new Error(`postage answered ${answer.status}`);
  const { cents: postage } = (await answer.json()) as { cents: number };

  const order = await inTransaction(async (db) => {
    const { rows } = await db.query<{ id: string; placed_at: Date }>(
      `INSERT INTO orders (cafe_id, goods_cents, postage_cents, grams)
       VALUES ($1, $2, $3, $4) RETURNING id, placed_at`,
      [cafe.id, goods, postage, grams],
    );
    await db.query(
      `INSERT INTO order_lines (order_id, tea_id, bags, bag_cents)
       SELECT $1, l.tea_id, l.bags, l.bag_cents
         FROM unnest($2::uuid[], $3::int[], $4::int[]) AS l (tea_id, bags, bag_cents)`,
      [
        rows[0]?.id,
        teas.map((tea) => tea.id),
        teas.map((tea) => bags.get(tea.id)),
        teas.map((tea) => tea.bag_cents),
      ],
    );
    return rows[0];
  });
  return reply.code(201).send({ ...order, goodsCents: goods, postageCents: postage });
});

app.get("/orders", async (request) => {
  const cafe = await cafeOf(request);
  const { page } = pageQuery.parse(request.query);
  const { rows } = await pool.query(
    `SELECT id, placed_at, goods_cents, postage_cents, label_ref FROM orders
      WHERE cafe_id = $1 ORDER BY placed_at DESC, id LIMIT 25 OFFSET $2`,
    [cafe.id, (page - 1) * 25],
  );
  return { orders: rows };
});

app.setErrorHandler((error, request, reply) => {
  if (error instanceof Refusal) {
    return reply.code(error.status).send({ problem: error.problem });
  }
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "request-incomplete" });
  }
  const status = (error as { statusCode?: number }).statusCode;
  if (status && status >= 400 && status < 500) {
    return reply.code(status).send({ problem: "request-refused" });
  }
  request.log.error(error);
  return reply.code(500).send({ problem: "try-again-later" });
});

process.on("SIGTERM", async () => {
  await app.close();
  await pool.end();
});

await app.listen({ port: 8000, host: "0.0.0.0" });
