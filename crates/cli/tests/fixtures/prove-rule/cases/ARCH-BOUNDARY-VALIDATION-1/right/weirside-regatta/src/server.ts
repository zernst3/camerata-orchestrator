import { createHash, timingSafeEqual } from "node:crypto";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import { and, asc, desc, eq, gt } from "drizzle-orm";
import { drizzle } from "drizzle-orm/node-postgres";
import Fastify, { type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

import { boatClasses, clubSessions, clubs, entries, regattas } from "./schema.js";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    OFFICE_TOKEN: z.string().min(32),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const db = drizzle(pool);

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 32 * 1024,
});

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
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

const idParams = z.object({ id: z.uuid() });

function sha256(text: string): Buffer {
  return createHash("sha256").update(text).digest();
}

function bearer(request: FastifyRequest): string {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  return scheme === "Bearer" && token ? token : "";
}

/** The club whose captain sent the request. */
async function clubOf(request: FastifyRequest): Promise<string> {
  const found = await db
    .select({ clubId: clubSessions.clubId })
    .from(clubSessions)
    .where(
      and(
        eq(clubSessions.tokenHash, sha256(bearer(request)).toString("hex")),
        gt(clubSessions.expiresAt, new Date()),
      ),
    );
  if (!found[0]) {
    throw new Refusal(401, "signed-out");
  }
  return found[0].clubId;
}

function officeOnly(request: FastifyRequest) {
  if (!timingSafeEqual(sha256(bearer(request)), sha256(settings.OFFICE_TOKEN))) {
    throw new Refusal(401, "office-only");
  }
}

const crewList = z.array(z.string().trim().min(2).max(80)).min(1).max(9);

const newEntry = z.object({
  boatName: z.string().trim().min(1).max(60),
  boatClass: z.enum(boatClasses),
  crew: crewList,
});

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/regattas", async () => {
  const coming = await db
    .select()
    .from(regattas)
    .where(gt(regattas.startsAt, new Date()))
    .orderBy(asc(regattas.startsAt))
    .limit(50);
  return { regattas: coming };
});

/** The public start list. A boat stands on it once its fee has arrived. */
app.get("/regattas/:id/start-list", async (request) => {
  const { id } = idParams.parse(request.params);
  const boats = await db
    .select({ boat: entries.boatName, boatClass: entries.boatClass, club: clubs.name })
    .from(entries)
    .innerJoin(clubs, eq(clubs.id, entries.clubId))
    .where(and(eq(entries.regattaId, id), eq(entries.feePaid, true)))
    .orderBy(asc(entries.boatClass), asc(entries.boatName))
    .limit(400);
  return { boats };
});

app.post("/regattas/:id/entries", async (request, reply) => {
  const clubId = await clubOf(request);
  const { id } = idParams.parse(request.params);
  const [regatta] = await db
    .select({ entryFeeCents: regattas.entryFeeCents })
    .from(regattas)
    .where(and(eq(regattas.id, id), gt(regattas.entriesCloseAt, new Date())));
  if (!regatta) {
    throw new Refusal(404, "no-open-regatta");
  }
  const boat = newEntry.parse(request.body);
  const [entry] = await db
    .insert(entries)
    .values({ ...boat, regattaId: id, clubId, feeCents: regatta.entryFeeCents })
    .returning({ id: entries.id, feeCents: entries.feeCents });
  return reply.code(201).send(entry);
});

app.get("/entries", async (request) => {
  const clubId = await clubOf(request);
  const own = await db
    .select()
    .from(entries)
    .where(eq(entries.clubId, clubId))
    .orderBy(desc(entries.createdAt))
    .limit(100);
  return { entries: own };
});

const entryChange = z.object({
  boatName: z.string().trim().min(1).max(60).optional(),
  crew: crewList.optional(),
});

/** Crews change often, so a club may send only what is new. */
app.patch("/entries/:id", async (request, reply) => {
  const clubId = await clubOf(request);
  const { id } = idParams.parse(request.params);
  const change = entryChange.parse(request.body);
  if (Object.keys(change).length === 0) {
    throw new Refusal(400, "nothing-to-change");
  }
  const changed = await db
    .update(entries)
    .set({ ...change })
    .where(and(eq(entries.id, id), eq(entries.clubId, clubId)))
    .returning({ id: entries.id });
  if (!changed[0]) {
    throw new Refusal(404, "entry");
  }
  return reply.code(204).send();
});

/** The office ticks off a fee when the transfer is on the bank statement. */
app.put("/office/entries/:id/fee", async (request, reply) => {
  officeOnly(request);
  const { id } = idParams.parse(request.params);
  const noted = await db
    .update(entries)
    .set({ feePaid: true })
    .where(eq(entries.id, id))
    .returning({ id: entries.id });
  if (!noted[0]) {
    throw new Refusal(404, "entry");
  }
  return reply.code(204).send();
});

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
  if (error instanceof Refusal) {
    return reply.code(error.status).send({ problem: error.problem });
  }
  if (error instanceof z.ZodError) {
    const fields = error.issues.map((issue) => issue.path.join("."));
    return reply.code(400).send({ problem: "form", fields });
  }
  if (error.statusCode && error.statusCode < 500) {
    return reply.code(error.statusCode).send({ problem: "request" });
  }
  request.log.error({ kind: error.name }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, async () => {
    await app.close();
    await pool.end();
  });
}

await app.listen({ host: "0.0.0.0", port: settings.PORT });
