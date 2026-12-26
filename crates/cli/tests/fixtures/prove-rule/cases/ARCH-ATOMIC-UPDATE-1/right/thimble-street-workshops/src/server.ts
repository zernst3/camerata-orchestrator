import { createHash } from "node:crypto";

import rateLimit from "@fastify/rate-limit";
import { and, asc, eq, gt, gte, sql } from "drizzle-orm";
import { drizzle } from "drizzle-orm/node-postgres";
import Fastify, { type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

import { fabricCuts, fabrics, guests, logins, seatsBooked, workshops } from "./schema.js";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const db = drizzle(pool);

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 16 * 1024,
});

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
});

await app.register(rateLimit, { max: 100, timeWindow: "1 minute" });

/** An answer that is sent to the caller as it is. */
class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

app.setErrorHandler((error, request, reply) => {
  if (error instanceof Refusal) {
    return reply.code(error.status).send({ problem: error.problem });
  }
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form" });
  }
  const status = (error as { statusCode?: number }).statusCode ?? 500;
  if (status < 500) {
    return reply.code(status).send({ problem: "request" });
  }
  request.log.error({ kind: error instanceof Error ? error.name : "unknown" }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

async function signedInGuest(request: FastifyRequest): Promise<string> {
  const token = (request.headers.authorization ?? "").replace(/^Bearer /, "");
  const [login] = await db
    .select({ guestId: logins.guestId })
    .from(logins)
    .where(
      and(
        eq(logins.tokenHash, createHash("sha256").update(token).digest("hex")),
        gt(logins.expiresAt, new Date()),
      ),
    );
  if (!login) {
    throw new Refusal(401, "signed-out");
  }
  return login.guestId;
}

const idParams = z.object({ id: z.uuid() });

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/workshops", async () => {
  const coming = await db
    .select()
    .from(workshops)
    .where(gt(workshops.startsAt, new Date()))
    .orderBy(asc(workshops.startsAt))
    .limit(60);
  return { workshops: coming };
});

app.get("/me/workshops", async (request) => {
  const guestId = await signedInGuest(request);
  const booked = await db
    .select({ title: workshops.title, startsAt: workshops.startsAt, seats: seatsBooked.seats })
    .from(seatsBooked)
    .innerJoin(workshops, eq(workshops.id, seatsBooked.workshopId))
    .where(eq(seatsBooked.guestId, guestId))
    .orderBy(asc(workshops.startsAt))
    .limit(100);
  return { workshops: booked };
});

const seatsForm = z.object({ seats: z.number().int().min(1).max(4) });

/** Seats are paid at the door. A guest books once for each workshop. */
app.post("/workshops/:id/seats", async (request, reply) => {
  const guestId = await signedInGuest(request);
  const { id } = idParams.parse(request.params);
  const { seats } = seatsForm.parse(request.body);
  await db.transaction(async (tx) => {
    const [workshop] = await tx
      .select({ startsAt: workshops.startsAt })
      .from(workshops)
      .where(eq(workshops.id, id));
    if (!workshop || workshop.startsAt <= new Date()) {
      throw new Refusal(404, "no-such-workshop");
    }
    const booked = await tx
      .insert(seatsBooked)
      .values({ workshopId: id, guestId, seats })
      .onConflictDoNothing()
      .returning({ seats: seatsBooked.seats });
    if (booked.length === 0) {
      throw new Refusal(409, "booked-already");
    }
    const taken = await tx
      .update(workshops)
      .set({ seatsLeft: sql`${workshops.seatsLeft} - ${seats}` })
      .where(and(eq(workshops.id, id), gte(workshops.seatsLeft, seats)))
      .returning({ seatsLeft: workshops.seatsLeft });
    if (taken.length === 0) {
      throw new Refusal(409, "not-enough-seats");
    }
  });
  return reply.code(201).send({ seats });
});

app.get("/fabrics", async () => {
  const onTheRoll = await db.select().from(fabrics).orderBy(asc(fabrics.name)).limit(200);
  return { fabrics: onTheRoll };
});

/** The shop doesn't sell a last piece that is too short to sew with. */
const SHORTEST_REST = 30;

const cutForm = z.object({ cutId: z.uuid(), centimetres: z.number().int().min(20).max(500) });

app.post("/fabrics/:id/cuts", async (request, reply) => {
  const guestId = await signedInGuest(request);
  const { id } = idParams.parse(request.params);
  const { cutId, centimetres } = cutForm.parse(request.body);
  const setAside = await db.transaction(async (tx) => {
    const [fabric] = await tx
      .select({ left: fabrics.centimetresLeft })
      .from(fabrics)
      .where(eq(fabrics.id, id))
      .for("update");
    if (!fabric || fabric.left < centimetres) {
      throw new Refusal(409, "not-enough-fabric");
    }
    const rest = fabric.left - centimetres;
    const length = rest < SHORTEST_REST ? fabric.left : centimetres;
    const cut = await tx
      .insert(fabricCuts)
      .values({ id: cutId, fabricId: id, guestId, centimetres: length })
      .onConflictDoNothing()
      .returning({ id: fabricCuts.id });
    if (cut.length === 0) {
      throw new Refusal(409, "cut-already");
    }
    await tx
      .update(fabrics)
      .set({ centimetresLeft: fabric.left - length })
      .where(eq(fabrics.id, id));
    return length;
  });
  return reply.code(201).send({ centimetres: setAside });
});

app.get("/me", async (request) => {
  const guestId = await signedInGuest(request);
  const [guest] = await db
    .select({ name: guests.name, email: guests.email })
    .from(guests)
    .where(eq(guests.id, guestId));
  return { guest };
});

app.addHook("onClose", async () => {
  await pool.end();
});

process.on("SIGTERM", () => {
  void app.close();
});

await app.listen({ host: "0.0.0.0", port: settings.PORT });
