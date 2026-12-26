import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify from "fastify";
import pg from "pg";
import { z } from "zod";

import { cabinCards } from "./cabins.js";
import { quoteFor } from "./pricing.js";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 6,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});

const app = Fastify({ logger: true, trustProxy: settings.PROXY_ADDRESS, bodyLimit: 8 * 1024 });

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
});

await app.register(helmet);
await app.register(rateLimit, { max: 60, timeWindow: "1 minute" });

const stayForm = z.object({
  cabinId: z.string().max(40),
  from: z.iso.date(),
  to: z.iso.date(),
  guests: z.number().int().min(1).max(12),
});

const bookingForm = stayForm.extend({
  name: z.string().trim().min(2).max(100),
  email: z.email().max(200),
});

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/cabins", async () => ({ cabins: cabinCards() }));

app.post("/quotes", async (request, reply) => {
  const quote = quoteFor(stayForm.parse(request.body));
  return quote ?? reply.code(409).send({ problem: "stay-not-possible" });
});

/** Guests pay when they arrive. The table refuses two stays in one cabin that overlap. */
app.post("/bookings", async (request, reply) => {
  const form = bookingForm.parse(request.body);
  const quote = quoteFor(form);
  if (!quote || Date.parse(form.from) <= Date.now()) {
    return reply.code(409).send({ problem: "stay-not-possible" });
  }
  try {
    const { rows } = await pool.query<{ id: string }>(
      `INSERT INTO bookings (cabin_id, stay, guests, name, email, total_cents)
       VALUES ($1, daterange($2::date, $3::date), $4, $5, $6, $7) RETURNING id`,
      [form.cabinId, form.from, form.to, form.guests, form.name, form.email, quote.totalCents],
    );
    return reply.code(201).send({ id: rows[0]?.id, ...quote });
  } catch (error) {
    if (error instanceof pg.DatabaseError && error.code === "23P01") {
      return reply.code(409).send({ problem: "cabin-taken" });
    }
    throw error;
  }
});

app.setErrorHandler((error, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form-incomplete" });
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

await app.listen({ port: settings.PORT, host: "0.0.0.0" });
