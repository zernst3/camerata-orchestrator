import fastifyJwt from "@fastify/jwt";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    LOGIN_PUBLIC_KEY: z.string().min(1),
    LOGIN_ISSUER: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const app = Fastify({ logger: true, bodyLimit: 20_000 });
pool.on("error", (error) => app.log.error({ name: error.name }, "an idle connection failed"));

await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });
await app.register(fastifyJwt, {
  secret: { public: settings.LOGIN_PUBLIC_KEY },
  verify: { algorithms: ["RS256"], allowedIss: settings.LOGIN_ISSUER },
});

app.get("/healthz", async () => ({ status: "ok" }));

/** An answer that is sent to the caller as it is. */
class Refusal extends Error {
  constructor(
    readonly statusCode: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

const hiveParams = z.object({ hiveId: z.uuid() });

async function keeperOf(request: FastifyRequest): Promise<string> {
  await request.jwtVerify().catch(() => {
    throw new Refusal(401, "signed-out");
  });
  return z.object({ sub: z.uuid() }).parse(request.user).sub;
}

/** The hive in the address, when the caller is one of its keepers. */
async function ownHive(request: FastifyRequest): Promise<string> {
  const keeperId = await keeperOf(request);
  const params = hiveParams.safeParse(request.params);
  if (!params.success) throw new Refusal(404, "hive");
  const found = await pool.query("SELECT 1 FROM hive_keepers WHERE hive_id = $1 AND keeper_id = $2", [
    params.data.hiveId,
    keeperId,
  ]);
  if (!found.rowCount) throw new Refusal(404, "hive");
  return params.data.hiveId;
}

app.get("/hives", async (request) => {
  const keeperId = await keeperOf(request);
  const found = await pool.query(
    `SELECT h.id, h.label, a.name AS apiary, b.name AS breed
       FROM hive_keepers k
       JOIN hives h ON h.id = k.hive_id
       JOIN apiaries a ON a.id = h.apiary_id
       JOIN breeds b ON b.code = h.breed_code
      WHERE k.keeper_id = $1
      ORDER BY a.name, h.label LIMIT 100`,
    [keeperId],
  );
  return { hives: found.rows };
});

/** The page of a hive: its last twenty visits, newest first. */
app.get("/hives/:hiveId/inspections", async (request) => {
  const hiveId = await ownHive(request);
  const found = await pool.query(
    `SELECT id, inspected_at, frames_of_brood, queen_seen, notes
       FROM inspections
      WHERE hive_id = $1
      ORDER BY inspected_at DESC LIMIT 20`,
    [hiveId],
  );
  return { inspections: found.rows };
});

const inspectionForm = z.object({
  framesOfBrood: z.number().int().min(0).max(20),
  queenSeen: z.boolean(),
  notes: z.string().trim().max(2000).default(""),
});

app.post("/hives/:hiveId/inspections", async (request, reply) => {
  const hiveId = await ownHive(request);
  const form = inspectionForm.safeParse(request.body);
  if (!form.success) throw new Refusal(400, "form");
  const added = await pool.query<{ id: string }>(
    `INSERT INTO inspections (hive_id, frames_of_brood, queen_seen, notes)
     VALUES ($1, $2, $3, $4) RETURNING id`,
    [hiveId, form.data.framesOfBrood, form.data.queenSeen, form.data.notes],
  );
  return reply.code(201).send({ id: added.rows[0]?.id });
});

/** Honey of the last seasons, one line for each year. */
app.get("/hives/:hiveId/harvests", async (request) => {
  const hiveId = await ownHive(request);
  const found = await pool.query(
    `SELECT extract(year FROM taken_on)::int AS season, sum(grams)::int AS grams
       FROM harvests
      WHERE hive_id = $1
      GROUP BY season ORDER BY season DESC LIMIT 10`,
    [hiveId],
  );
  return { seasons: found.rows };
});

app.setErrorHandler((error, request, reply) => {
  if (error instanceof Refusal) {
    return reply.code(error.statusCode).send({ problem: error.problem });
  }
  const status = (error as { statusCode?: number }).statusCode ?? 500;
  if (status >= 500) request.log.error({ name: (error as Error).name }, "request failed");
  return reply.code(status).send({ problem: status >= 500 ? "server" : "request" });
});

await app.listen({ port: settings.PORT, host: "0.0.0.0" });

process.on("SIGTERM", () => {
  void app.close().then(() => pool.end());
});
