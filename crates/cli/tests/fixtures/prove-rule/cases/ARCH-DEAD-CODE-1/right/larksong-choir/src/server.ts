import { createHash } from "node:crypto";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyRequest } from "fastify";
import { z } from "zod";

import { pool, type VoicePart } from "./db.js";
import { placeSingers, type Singer } from "./seating.js";

const settings = z
  .object({
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 16 * 1024,
});

await app.register(helmet);
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });

class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

type Member = { id: string; first_name: string; part: VoicePart; leads: boolean };

/** The member whose phone sent the request. */
async function memberOf(request: FastifyRequest): Promise<Member> {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    throw new Refusal(401, "signed-out");
  }
  const { rows } = await pool.query<Member>(
    `SELECT m.id, m.first_name, m.part, m.leads
       FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now() AND m.left_at IS NULL`,
    [createHash("sha256").update(token).digest("hex")],
  );
  if (!rows[0]) {
    throw new Refusal(401, "signed-out");
  }
  return rows[0];
}

async function leaderOf(request: FastifyRequest): Promise<Member> {
  const member = await memberOf(request);
  if (!member.leads) {
    throw new Refusal(403, "leaders-only");
  }
  return member;
}

const idParams = z.object({ id: z.uuid() });
const rowsQuery = z.object({ rows: z.coerce.number().int().min(1).max(8).default(3) });
const answerForm = z.object({ coming: z.boolean(), reason: z.string().trim().max(200).default("") });
const rehearsalForm = z.object({
  startsAt: z.iso.datetime({ offset: true }),
  hall: z.string().trim().min(2).max(80),
});

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/rehearsals", async (request) => {
  const member = await memberOf(request);
  const { rows } = await pool.query(
    `SELECT r.id, r.starts_at, r.hall, a.coming
       FROM rehearsals r
       LEFT JOIN answers a ON a.rehearsal_id = r.id AND a.member_id = $1
      WHERE r.starts_at > now()
      ORDER BY r.starts_at
      LIMIT 40`,
    [member.id],
  );
  return { rehearsals: rows };
});

app.post("/rehearsals", async (request, reply) => {
  await leaderOf(request);
  const form = rehearsalForm.parse(request.body);
  const { rows } = await pool.query(
    "INSERT INTO rehearsals (starts_at, hall) VALUES ($1, $2) RETURNING id, starts_at, hall",
    [form.startsAt, form.hall],
  );
  return reply.code(201).send(rows[0]);
});

app.put("/rehearsals/:id/answer", async (request, reply) => {
  const member = await memberOf(request);
  const { id } = idParams.parse(request.params);
  const form = answerForm.parse(request.body);
  const { rowCount } = await pool.query(
    `INSERT INTO answers (rehearsal_id, member_id, coming, reason)
     SELECT id, $2, $3, $4 FROM rehearsals WHERE id = $1 AND starts_at > now()
     ON CONFLICT (rehearsal_id, member_id)
     DO UPDATE SET coming = excluded.coming, reason = excluded.reason, answered_at = now()`,
    [id, member.id, form.coming, form.reason],
  );
  if (rowCount === 0) {
    throw new Refusal(404, "no-such-rehearsal");
  }
  return reply.code(204).send();
});

/** How many singers of each part have said that they are coming. */
app.get("/rehearsals/:id/parts", async (request) => {
  await leaderOf(request);
  const { id } = idParams.parse(request.params);
  const { rows } = await pool.query<{ part: VoicePart; coming: number }>(
    `SELECT m.part, count(*)::int AS coming
       FROM answers a JOIN members m ON m.id = a.member_id
      WHERE a.rehearsal_id = $1 AND a.coming AND m.left_at IS NULL
      GROUP BY m.part
      ORDER BY m.part`,
    [id],
  );
  return { parts: rows };
});

/** Where everybody who is coming stands. */
app.get("/rehearsals/:id/places", async (request) => {
  await leaderOf(request);
  const { id } = idParams.parse(request.params);
  const { rows: rowCount } = rowsQuery.parse(request.query);
  const { rows } = await pool.query<Singer>(
    `SELECT m.id, m.first_name AS name, m.part, m.height_cm AS "heightCm"
       FROM answers a JOIN members m ON m.id = a.member_id
      WHERE a.rehearsal_id = $1 AND a.coming AND m.left_at IS NULL`,
    [id],
  );
  return { rows: placeSingers(rows, rowCount) };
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

await app.listen({ port: settings.PORT, host: "0.0.0.0" });
