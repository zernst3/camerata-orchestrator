/** Larkspur: ten minutes of a new language a day, in writing and out loud. Anybody can join. */
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";

import cookie from "@fastify/cookie";
import rateLimit from "@fastify/rate-limit";
import files from "@fastify/static";
import Fastify, { type FastifyReply, type FastifyRequest } from "fastify";
import OpenAI from "openai";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    OPENAI_API_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const openai = new OpenAI({ apiKey: settings.OPENAI_API_KEY, timeout: 30_000, maxRetries: 1 });

const REMARKS_A_DAY = 40;
const TALKS_A_DAY = 3;

type Learner = { id: string; language: string };

const app = Fastify({ logger: true, bodyLimit: 20_000, trustProxy: "loopback" });
pool.on("error", (error) => app.log.error({ kind: error.name }, "lost a database connection"));

await app.register(cookie);
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });
await app.register(files, { root: fileURLToPath(new URL("../dist", import.meta.url)) });

app.addHook("onRequest", async (_request, reply) => {
  reply.headers({ "x-content-type-options": "nosniff", "x-frame-options": "DENY" });
});

/** Browsers name the site a request was sent from; only our own pages may post here. */
app.addHook("onRequest", async (request, reply) => {
  if (request.method !== "GET" && request.headers.origin !== appOrigin) {
    return reply.code(403).send({ problem: "other-site" });
  }
});

async function signedIn(request: FastifyRequest, reply: FastifyReply): Promise<Learner | undefined> {
  const token = request.cookies["larkspur_session"] ?? "";
  const found = await pool.query<Learner>(
    `SELECT l.id, l.language FROM sessions s JOIN learners l ON l.id = s.learner_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  if (!found.rows[0]) {
    reply.code(401).send({ problem: "signed-out" });
  }
  return found.rows[0];
}

/** Takes one from what a learner may ask for today, or answers that it is used up. */
async function takeOne(learner: Learner, kind: string, aDay: number, reply: FastifyReply) {
  const taken = await pool.query(
    `INSERT INTO daily_uses (learner_id, kind, day, uses) VALUES ($1, $2, current_date, 1)
     ON CONFLICT (learner_id, kind, day) DO UPDATE SET uses = daily_uses.uses + 1
      WHERE daily_uses.uses < $3 RETURNING uses`,
    [learner.id, kind, aDay],
  );
  if (taken.rowCount !== 1) {
    reply.code(429).send({ problem: "tomorrow-again" });
  }
  return taken.rowCount === 1;
}

app.get("/api/sentences", async (request, reply) => {
  const learner = await signedIn(request, reply);
  if (!learner) {
    return reply;
  }
  const found = await pool.query(
    `SELECT id, sentence, meaning FROM sentences
      WHERE language = $1 AND for_day = current_date ORDER BY id LIMIT 10`,
    [learner.language],
  );
  return { language: learner.language, sentences: found.rows };
});

app.post("/api/remarks", async (request, reply) => {
  const learner = await signedIn(request, reply);
  const form = z.object({ sentence: z.string().min(2).max(400) }).safeParse(request.body);
  if (!learner || !form.success) {
    return learner ? reply.code(400).send({ problem: "form" }) : reply;
  }
  if (!(await takeOne(learner, "remark", REMARKS_A_DAY, reply))) {
    return reply;
  }
  const answer = await openai.responses.create({
    model: "gpt-6-luna",
    instructions: `Correct one sentence in ${learner.language} and explain it in two lines.`,
    input: form.data.sentence,
    max_output_tokens: 1500,
  });
  return { remark: answer.status === "completed" ? answer.output_text : "" };
});

app.put("/api/sentences/:id/known", async (request, reply) => {
  const learner = await signedIn(request, reply);
  const params = z.object({ id: z.coerce.number().int().positive() }).safeParse(request.params);
  if (!learner || !params.success) {
    return learner ? reply.code(404).send({ problem: "sentence" }) : reply;
  }
  await pool.query(
    `INSERT INTO known_sentences (learner_id, sentence_id)
     SELECT $1, id FROM sentences WHERE id = $2 AND language = $3 ON CONFLICT DO NOTHING`,
    [learner.id, params.data.id, learner.language],
  );
  return { status: "known" };
});

/** The browser talks to the voice model itself, with a pass that is good for one minute. */
app.post("/api/talks", async (request, reply) => {
  const learner = await signedIn(request, reply);
  if (!learner || !(await takeOne(learner, "talk", TALKS_A_DAY, reply))) {
    return reply;
  }
  const pass = await openai.realtime.clientSecrets.create({
    expires_after: { anchor: "created_at", seconds: 60 },
    session: {
      type: "realtime",
      model: "gpt-realtime-2.1",
      instructions: `Chat slowly in simple ${learner.language} about everyday things.`,
      max_output_tokens: 800,
    },
  });
  return { key: pass.value };
});

app.setErrorHandler((error, request, reply) => {
  // Fastify says in `statusCode` that it refused the request: too big, unreadable or too often.
  const status = error instanceof Error && "statusCode" in error ? Number(error.statusCode) : 500;
  if (status >= 400 && status < 500) {
    return reply.code(status).send({ problem: status === 429 ? "too-fast" : "form" });
  }
  const known = error instanceof OpenAI.APIError;
  request.log.error({ kind: error instanceof Error ? error.name : "unknown" }, "request failed");
  return reply.code(known ? 502 : 500).send({ problem: known ? "no-answer" : "server" });
});

process.on("SIGTERM", () => {
  app.close().then(() => pool.end(), () => app.log.error("closing failed"));
});

await app.listen({ port: settings.PORT, host: "127.0.0.1" });
