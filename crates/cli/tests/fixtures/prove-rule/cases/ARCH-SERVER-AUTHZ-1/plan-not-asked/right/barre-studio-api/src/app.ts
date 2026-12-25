import { createHash, randomUUID } from "node:crypto";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyReply, type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });

type Feature = "reminders" | "exports";
type Plan = "starter" | "ensemble";

/** What a studio gets for its plan. The web app shows a page or a button by the same list. */
const planFeatures: Record<Plan, Feature[]> = {
  starter: [],
  ensemble: ["reminders", "exports"],
};

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 64 * 1024,
  genReqId: () => randomUUID(),
});

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
});

await app.register(helmet);
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });

const studioParams = z.object({ studioId: z.uuid() });

function studioOf(request: FastifyRequest): string {
  return studioParams.parse(request.params).studioId;
}

async function signedInTeacher(request: FastifyRequest): Promise<string | undefined> {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    return undefined;
  }
  const found = await pool.query<{ teacher_id: string }>(
    "SELECT teacher_id FROM sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0]?.teacher_id;
}

/** Lets a request pass when the signed-in teacher works at the studio of the address. */
async function studioTeam(request: FastifyRequest, reply: FastifyReply) {
  const teacher = await signedInTeacher(request);
  if (!teacher) {
    return reply.code(401).send({ problem: "signed-out" });
  }
  const works = await pool.query(
    "SELECT 1 FROM studio_teachers WHERE studio_id = $1 AND teacher_id = $2",
    [studioOf(request), teacher],
  );
  if (works.rowCount === 0) {
    return reply.code(404).send({ problem: "studio" });
  }
}

/** Lets a request pass when the plan of the studio includes the feature. */
function planWith(feature: Feature) {
  return async (request: FastifyRequest, reply: FastifyReply) => {
    const found = await pool.query<{ plan: Plan }>("SELECT plan FROM studios WHERE id = $1", [
      studioOf(request),
    ]);
    const plan = found.rows[0]?.plan;
    if (!plan || !planFeatures[plan].includes(feature)) {
      return reply.code(402).send({ problem: "plan", feature });
    }
  };
}

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/studios/:studioId", { preHandler: [studioTeam] }, async (request) => {
  const found = await pool.query<{ name: string; city: string; plan: Plan }>(
    "SELECT name, city, plan FROM studios WHERE id = $1",
    [studioOf(request)],
  );
  const studio = found.rows[0]!;
  return { ...studio, features: planFeatures[studio.plan] };
});

/** The timetable that studios put on their own websites. */
app.get("/studios/:studioId/timetable", async (request) => {
  const classes = await pool.query<{ title: string; level: string; starts_at: Date }>(
    `SELECT title, level, starts_at FROM classes
      WHERE studio_id = $1 AND published AND starts_at BETWEEN now() AND now() + interval '14 days'
      ORDER BY starts_at LIMIT 200`,
    [studioOf(request)],
  );
  return { classes: classes.rows };
});

const newClass = z.object({
  title: z.string().trim().min(1).max(80),
  level: z.enum(["children", "beginners", "advanced"]),
  startsAt: z.iso.datetime(),
  places: z.number().int().min(1).max(60),
});

app.post("/studios/:studioId/classes", { preHandler: [studioTeam] }, async (request, reply) => {
  const form = newClass.parse(request.body);
  const added = await pool.query<{ id: string }>(
    `INSERT INTO classes (studio_id, title, level, starts_at, places, published)
     VALUES ($1, $2, $3, $4, $5, true) RETURNING id`,
    [studioOf(request), form.title, form.level, form.startsAt, form.places],
  );
  return reply.code(201).send({ id: added.rows[0]!.id });
});

const reminderForm = z.object({ hoursBefore: z.number().int().min(2).max(72) });

app.put(
  "/studios/:studioId/reminders",
  { preHandler: [studioTeam, planWith("reminders")] },
  async (request, reply) => {
    const form = reminderForm.parse(request.body);
    await pool.query("UPDATE studios SET reminder_hours = $2 WHERE id = $1", [
      studioOf(request),
      form.hoursBefore,
    ]);
    return reply.code(204).send();
  },
);

function csvCell(value: string | null): string {
  const text = value ?? "";
  const plain = /^[=+\-@\t\r]/.test(text) ? `'${text}` : text;
  return `"${plain.replaceAll('"', '""')}"`;
}

app.get(
  "/studios/:studioId/dancers.csv",
  { preHandler: [studioTeam, planWith("exports")] },
  async (request, reply) => {
    const dancers = await pool.query<{ name: string; email: string; phone: string | null }>(
      `SELECT name, email, phone FROM dancers
        WHERE studio_id = $1 AND left_at IS NULL ORDER BY name LIMIT 5000`,
      [studioOf(request)],
    );
    const lines = dancers.rows.map((d) => [d.name, d.email, d.phone].map(csvCell).join(","));
    return reply
      .header("content-type", "text/csv; charset=utf-8")
      .header("content-disposition", 'attachment; filename="dancers.csv"')
      .header("cache-control", "no-store")
      .send(["name,email,phone", ...lines].join("\r\n"));
  },
);

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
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
