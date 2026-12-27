import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import path from "node:path";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyReply, type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
    CATALOGUE: z.string().default("/srv/saltmarsh/catalogue.pdf"),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 5_000,
});

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 32 * 1024,
});

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
});

await app.register(helmet);
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });

declare module "fastify" {
  interface FastifyRequest {
    gardener: string;
  }
}
app.decorateRequest("gardener", "");

const byId = z.object({ id: z.uuid() });

/** Lets a request pass when it carries a session, and notes whose it is. */
async function gardenerOnly(request: FastifyRequest, reply: FastifyReply) {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  if (scheme === "Bearer" && token) {
    const found = await pool.query<{ gardener_id: string }>(
      "SELECT gardener_id FROM sessions WHERE token_hash = $1 AND expires_at > now()",
      [createHash("sha256").update(token).digest("hex")],
    );
    if (found.rows[0]) {
      request.gardener = found.rows[0].gardener_id;
      return;
    }
  }
  return reply.code(401).send({ problem: "signed-out" });
}

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/seeds", async () => {
  const found = await pool.query(
    `SELECT id, variety, packets, harvested_in FROM seeds
      WHERE packets > 0 ORDER BY added_at DESC LIMIT 100`,
  );
  return { seeds: found.rows };
});

/** The printed catalogue of the season, the same file for everybody. */
app.get("/catalogue.pdf", async (_request, reply) => {
  const { size } = await stat(path.resolve(settings.CATALOGUE));
  return reply
    .header("content-type", "application/pdf")
    .header("content-length", size)
    .header("cache-control", "public, max-age=86400")
    .send(createReadStream(path.resolve(settings.CATALOGUE)));
});

const seedForm = z.object({
  variety: z.string().trim().min(2).max(80),
  packets: z.number().int().min(1).max(50),
  harvestedIn: z.number().int().min(2015).max(2100),
});

app.post("/seeds", { preHandler: gardenerOnly }, async (request, reply) => {
  const form = seedForm.parse(request.body);
  const added = await pool.query<{ id: string }>(
    `INSERT INTO seeds (gardener_id, variety, packets, harvested_in)
     VALUES ($1, $2, $3, $4) RETURNING id`,
    [request.gardener, form.variety, form.packets, form.harvestedIn],
  );
  return reply.code(201).send({ id: added.rows[0]!.id });
});

const swapForm = z.object({ wanted: z.uuid(), offered: z.uuid() });

app.post("/swaps", { preHandler: gardenerOnly }, async (request, reply) => {
  const form = swapForm.parse(request.body);
  const added = await pool.query<{ id: string }>(
    `INSERT INTO swaps (asked_by, asked_of, wanted_seed, offered_seed, state)
     SELECT $1, wanted.gardener_id, wanted.id, offered.id, 'open'
       FROM seeds wanted, seeds offered
      WHERE wanted.id = $2 AND wanted.packets > 0 AND wanted.gardener_id <> $1
        AND offered.id = $3 AND offered.packets > 0 AND offered.gardener_id = $1
     RETURNING id`,
    [request.gardener, form.wanted, form.offered],
  );
  if (!added.rows[0]) {
    return reply.code(409).send({ problem: "seeds" });
  }
  return reply.code(201).send({ id: added.rows[0].id });
});

/** Closes a swap that somebody asked for and takes one packet from each side. */
app.post("/swaps/:id/accept", { preHandler: gardenerOnly }, async (request, reply) => {
  const { id } = byId.parse(request.params);
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const closed = await client.query<{ wanted_seed: string; offered_seed: string }>(
      `UPDATE swaps SET state = 'accepted', closed_at = now()
        WHERE id = $1 AND asked_of = $2 AND state = 'open'
        RETURNING wanted_seed, offered_seed`,
      [id, request.gardener],
    );
    const swap = closed.rows[0];
    if (swap) {
      // The table refuses a number of packets below zero.
      await client.query("UPDATE seeds SET packets = packets - 1 WHERE id = ANY($1::uuid[])", [
        [swap.wanted_seed, swap.offered_seed],
      ]);
    }
    await client.query("COMMIT");
    if (!swap) {
      return reply.code(404).send({ problem: "swap" });
    }
    return reply.send({ id, state: "accepted" });
  } catch (error) {
    await client.query("ROLLBACK");
    throw error;
  } finally {
    client.release();
  }
});

app.post("/swaps/:id/decline", { preHandler: gardenerOnly }, async (request, reply) => {
  const { id } = byId.parse(request.params);
  const closed = await pool.query(
    `UPDATE swaps SET state = 'declined', closed_at = now()
      WHERE id = $1 AND asked_of = $2 AND state = 'open'`,
    [id, request.gardener],
  );
  if (closed.rowCount === 0) {
    return reply.code(404).send({ problem: "swap" });
  }
  return { id, state: "declined" };
});

app.setErrorHandler((error: Error & { statusCode?: number; constraint?: string }, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
  }
  if (error instanceof pg.DatabaseError && error.constraint === "seeds_packets_not_negative") {
    return reply.code(409).send({ problem: "gone" });
  }
  if (error.statusCode && error.statusCode < 500) {
    return reply.code(error.statusCode).send({ problem: "request" });
  }
  request.log.error({ kind: error.name }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

/** Sessions that ran out are removed once an hour, as long as the program runs. */
const sweep = setInterval(() => {
  pool
    .query("DELETE FROM sessions WHERE expires_at < now() - interval '1 day'")
    .catch((error: Error) => app.log.warn({ kind: error.name }, "old sessions not removed"));
}, 60 * 60_000);

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, async () => {
    clearInterval(sweep);
    await app.close();
    await pool.end();
  });
}

await app.listen({ host: "0.0.0.0", port: settings.PORT });
