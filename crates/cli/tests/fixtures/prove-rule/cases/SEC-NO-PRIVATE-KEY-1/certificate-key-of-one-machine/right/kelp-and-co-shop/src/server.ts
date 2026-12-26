import { createPublicKey, verify, type KeyObject } from "node:crypto";
import { readFileSync } from "node:fs";

import rateLimit from "@fastify/rate-limit";
import Fastify from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    COURIER_KEY_FILE: z.string().min(1),
    SHOP_ORIGIN: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const PUBLIC_KEY_START = "-----BEGIN PUBLIC KEY-----";

function courierKey(file: string): KeyObject {
  const text = readFileSync(file, "utf8").trim();
  if (!text.startsWith(PUBLIC_KEY_START)) {
    throw new Error("COURIER_KEY_FILE holds no public key");
  }
  return createPublicKey(text);
}

const courier = courierKey(settings.COURIER_KEY_FILE);
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });

const app = Fastify({ bodyLimit: 64 * 1024, trustProxy: "uniquelocal", logger: { level: "warn" } });
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });
// The pool opens a new connection by itself when the database has closed an idle one.
pool.on("error", (error) => app.log.error({ kind: error.name }, "idle connection lost"));

const page = z.object({
  kind: z.enum(["soap", "salt", "snack", "gift"]).optional(),
  page: z.coerce.number().int().min(1).max(200).default(1),
});

const orderQuestion = z.object({
  number: z.string().regex(/^K-\d{6}$/),
  postcode: z.string().trim().min(3).max(10),
});

const courierMessage = z.object({
  id: z.string().min(8).max(80),
  parcel: z.string().regex(/^PEL[0-9]{10}$/),
  status: z.enum(["collected", "on_the_way", "delivered", "returned"]),
  at: z.iso.datetime(),
});

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/products", async (request, reply) => {
  const wanted = page.safeParse(request.query);
  if (!wanted.success) return reply.code(400).send({ problem: "search" });
  const found = await pool.query(
    `SELECT slug, name, grams, price_cents, in_stock > 0 AS available
       FROM products
      WHERE published_at <= now() AND ($1::text IS NULL OR kind = $1)
      ORDER BY name, slug LIMIT 24 OFFSET $2`,
    [wanted.data.kind ?? null, (wanted.data.page - 1) * 24],
  );
  return { products: found.rows };
});

app.get<{ Params: { slug: string } }>("/products/:slug", async (request, reply) => {
  const found = await pool.query(
    `SELECT slug, name, text, grams, price_cents, in_stock > 0 AS available
       FROM products WHERE slug = $1 AND published_at <= now()`,
    [request.params.slug.slice(0, 80)],
  );
  const product = found.rows[0];
  if (!product) return reply.code(404).send({ problem: "product" });
  return { product, link: new URL(`/p/${product.slug}`, settings.SHOP_ORIGIN).href };
});

/** Where a parcel is. The number and the postcode are both printed on the delivery note. */
app.post(
  "/order-status",
  { config: { rateLimit: { max: 10, timeWindow: "15 minutes" } } },
  async (request, reply) => {
    const question = orderQuestion.safeParse(request.body);
    if (!question.success) return reply.code(400).send({ problem: "form" });
    const found = await pool.query<{ status: string; status_at: Date | null }>(
      `SELECT status, status_at FROM orders
        WHERE number = $1 AND upper(replace(postcode, ' ', '')) = upper(replace($2, ' ', ''))`,
      [question.data.number, question.data.postcode],
    );
    const order = found.rows[0];
    if (!order) return reply.code(404).send({ problem: "order" });
    return { status: order.status, since: order.status_at };
  },
);

/** The courier's messages arrive as text, because the signature is about the exact bytes. */
app.register(async (scope) => {
  scope.removeContentTypeParser("application/json");
  scope.addContentTypeParser("application/json", { parseAs: "buffer" }, (_request, body, done) => {
    done(null, body);
  });

  scope.post("/courier/messages", async (request, reply) => {
    const body = request.body;
    const sentAt = Number(request.headers["pelican-sent-at"]);
    const signature = request.headers["pelican-signature"];
    if (!Buffer.isBuffer(body) || typeof signature !== "string" || !Number.isInteger(sentAt)) {
      return reply.code(400).send({ problem: "signature" });
    }
    const signed = Buffer.concat([Buffer.from(`${sentAt}.`), body]);
    const fresh = Math.abs(Date.now() / 1000 - sentAt) < 300;
    if (!fresh || !verify(null, signed, courier, Buffer.from(signature, "base64"))) {
      return reply.code(400).send({ problem: "signature" });
    }

    let content: unknown;
    try {
      content = JSON.parse(body.toString("utf8"));
    } catch {
      return reply.code(400).send({ problem: "message" });
    }
    const message = courierMessage.safeParse(content);
    if (!message.success) return reply.code(400).send({ problem: "message" });

    const { id, parcel, status, at } = message.data;
    await pool.query(
      `WITH first_time AS (
         INSERT INTO courier_messages (id, parcel) VALUES ($1, $2)
         ON CONFLICT (id) DO NOTHING RETURNING id)
       UPDATE orders SET status = $3, status_at = $4
        WHERE parcel = $2 AND (status_at IS NULL OR status_at < $4)
          AND EXISTS (SELECT 1 FROM first_time)`,
      [id, parcel, status, at],
    );
    return reply.code(204).send();
  });
});

app.setErrorHandler((error, request, reply) => {
  const status = (error as { statusCode?: number }).statusCode ?? 500;
  if (status < 500) return reply.code(status).send({ problem: "request" });
  const kind = error instanceof Error ? error.name : "unknown";
  request.log.error({ kind, route: request.routeOptions.url }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

app.addHook("onClose", async () => {
  await pool.end();
});

process.once("SIGTERM", () => {
  app.close().catch(() => process.exit(1));
});

await app.listen({ host: "0.0.0.0", port: settings.PORT });
