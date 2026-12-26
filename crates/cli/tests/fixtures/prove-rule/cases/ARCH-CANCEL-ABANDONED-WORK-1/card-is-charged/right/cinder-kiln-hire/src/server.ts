import { createHash } from "node:crypto";
import { EventEmitter } from "node:events";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PAYDESK_URL: z.url(),
    PAYDESK_KEY: z.string().min(1),
    DOORBOARD_URL: z.url(),
    DOORBOARD_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  bodyLimit: 32 * 1024,
});

pool.on("error", (error) => app.log.error({ kind: error.name }, "database connection lost"));

await app.register(helmet);
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });

/** The other service has looked at the request and said no. */
class Refused extends Error {}

/** The card desk takes the deposits, and the door board greets the potter of the day by name. */
const services = {
  paydesk: { url: settings.PAYDESK_URL, key: settings.PAYDESK_KEY },
  doorboard: { url: settings.DOORBOARD_URL, key: settings.DOORBOARD_KEY },
};

interface Extras {
  once?: string;
  signal?: AbortSignal;
}

async function send(service: keyof typeof services, path: string, body: object, extras: Extras) {
  const { url, key } = services[service];
  const answer = await fetch(new URL(path, url), {
    method: "POST",
    headers: {
      authorization: `Bearer ${key}`,
      "content-type": "application/json",
      ...(extras.once ? { "idempotency-key": extras.once } : {}),
    },
    body: JSON.stringify(body),
    signal: extras.signal,
  });
  if (answer.status >= 400 && answer.status < 500) {
    throw new Refused(`${service} answered ${answer.status}`);
  }
  if (!answer.ok) {
    throw new Error(`${service} answered ${answer.status}`);
  }
}

/** Waits for the work for so many milliseconds. No answer by then counts as a no. */
function within<T>(ms: number, work: Promise<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Refused("no answer in time")), ms);
    work.then(resolve, reject).finally(() => clearTimeout(timer));
  });
}

async function signedInPotter(request: FastifyRequest): Promise<string> {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  const found = await pool.query<{ potter_id: string }>(
    "SELECT potter_id FROM sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(scheme === "Bearer" && token ? token : "").digest("hex")],
  );
  const potter = found.rows[0]?.potter_id;
  if (!potter) {
    throw Object.assign(new Error("signed out"), { statusCode: 401 });
  }
  return potter;
}

app.get("/healthz", async () => ({ status: "ok" }));

/** The days on which the kiln is free. The page can do without the hint on quiet weekdays. */
app.get("/days", async () => {
  const [days, quiet] = await Promise.all([
    pool.query<{ day: string }>(
      `SELECT to_char(day, 'YYYY-MM-DD') AS day FROM kiln_days
        WHERE hired_by IS NULL AND day > current_date ORDER BY day LIMIT 60`,
    ),
    within(
      1_500,
      pool.query<{ weekday: string }>("SELECT weekday FROM quiet_weekdays LIMIT 3"),
    ).catch(() => undefined),
  ]);
  return { days: days.rows.map((d) => d.day), quiet: quiet?.rows.map((q) => q.weekday) ?? [] };
});

const temperatures = new EventEmitter().setMaxListeners(0);

/** The box at the kiln sends the temperature once a minute. */
app.post("/temperature", async (request, reply) => {
  const box = await pool.query("SELECT 1 FROM kiln_boxes WHERE key_hash = $1", [
    createHash("sha256").update(String(request.headers["x-box-key"] ?? "")).digest("hex"),
  ]);
  if (box.rowCount === 0) {
    return reply.code(401).send({ problem: "box" });
  }
  const { celsius } = z.object({ celsius: z.number().min(-40).max(1500) }).parse(request.body);
  temperatures.emit("reading", { celsius, at: new Date().toISOString() });
  return reply.code(204).send();
});

app.get("/temperature", async (request, reply) => {
  await signedInPotter(request);
  reply.hijack();
  reply.raw.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
  const show = (reading: object) => {
    // A phone that is behind leaves this reading out and gets the one of the next minute.
    if (!reply.raw.writableNeedDrain) {
      reply.raw.write(`data: ${JSON.stringify(reading)}\n\n`);
    }
  };
  temperatures.on("reading", show);
  reply.raw.on("close", () => temperatures.off("reading", show));
});

const hireParams = z.object({ hireId: z.uuid() });

app.post("/hires/:hireId/deposit", async (request, reply) => {
  const potter = await signedInPotter(request);
  const { hireId } = hireParams.parse(request.params);
  const found = await pool.query<{ card_token: string; deposit_cents: number; attempt: number }>(
    `UPDATE hires SET deposit = 'asked', attempt = attempt + 1, asked_at = now()
      WHERE id = $1 AND potter_id = $2 AND deposit IN ('open', 'refused')
      RETURNING card_token, deposit_cents, attempt`,
    [hireId, potter],
  );
  const hire = found.rows[0];
  if (!hire) {
    return reply.code(409).send({ problem: "This deposit can't be paid now" });
  }

  const reference = `${hireId}-${hire.attempt}`;
  const charge = { card: hire.card_token, amount_cents: hire.deposit_cents, reference };
  try {
    await send("paydesk", "/charges", charge, {
      once: reference,
      signal: AbortSignal.timeout(8_000),
    });
  } catch (error) {
    if (!(error instanceof Refused)) {
      request.log.warn({ hireId }, "deposit not known yet");
      return reply.code(202).send({ deposit: "asked" });
    }
    await pool.query("UPDATE hires SET deposit = 'refused' WHERE id = $1", [hireId]);
    return reply.code(402).send({ problem: "The deposit was not taken. Please try again." });
  }
  await pool.query("UPDATE hires SET deposit = 'paid' WHERE id = $1", [hireId]);
  return { deposit: "paid" };
});

const greetingForm = z.object({ text: z.string().trim().min(1).max(40) });

/** The door board shows the greeting on the day of the hire. */
app.put("/hires/:hireId/greeting", async (request, reply) => {
  const potter = await signedInPotter(request);
  const { hireId } = hireParams.parse(request.params);
  const { text } = greetingForm.parse(request.body);
  const found = await pool.query<{ day: string }>(
    `SELECT to_char(day, 'YYYY-MM-DD') AS day FROM hires
      WHERE id = $1 AND potter_id = $2 AND day >= current_date`,
    [hireId, potter],
  );
  const hire = found.rows[0];
  if (!hire) {
    return reply.code(404).send({ problem: "hire" });
  }

  const greeting = { day: hire.day, text };
  try {
    await send("doorboard", "/greetings", greeting, { signal: AbortSignal.timeout(4_000) });
  } catch (error) {
    if (!(error instanceof Refused)) {
      request.log.warn({ hireId }, "greeting not known yet");
      return reply.code(202).send({ board: "asked" });
    }
    return reply.code(422).send({ problem: "The board did not take the greeting. Try again." });
  }
  return { board: "shown" };
});

/** Asks the card desk about the deposits that it has not answered, all in one round. */
async function settleDeposits() {
  const open = await pool.query<{ id: string; attempt: number }>(
    `SELECT id, attempt FROM hires WHERE deposit = 'asked' AND asked_at < now() - interval '1 minute'
      ORDER BY asked_at LIMIT 20`,
  );
  for (const { id, attempt } of open.rows) {
    const path = `/charges/by-reference/${id}-${attempt}`;
    const answer = await fetch(new URL(path, settings.PAYDESK_URL), {
      headers: { authorization: `Bearer ${settings.PAYDESK_KEY}` },
      signal: AbortSignal.timeout(8_000),
    });
    if (!answer.ok && answer.status !== 404) {
      app.log.warn({ hireId: id, status: answer.status }, "card desk has no answer yet");
      continue;
    }
    const taken = answer.ok && z.object({ taken: z.boolean() }).parse(await answer.json()).taken;
    await pool.query("UPDATE hires SET deposit = $2 WHERE id = $1 AND deposit = 'asked'", [
      id,
      taken ? "paid" : "refused",
    ]);
  }
}

let round = Promise.resolve();
const rounds = setInterval(() => {
  round = round
    .then(settleDeposits)
    .catch((error: Error) => app.log.error({ kind: error.name }, "deposits not settled"));
}, 60_000);

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form" });
  }
  if (error.statusCode && error.statusCode < 500) {
    return reply.code(error.statusCode).send({ problem: "request" });
  }
  request.log.error({ kind: error.name }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

process.once("SIGTERM", async () => {
  setTimeout(() => process.exit(1), 20_000).unref();
  clearInterval(rounds);
  await app.close();
  await round;
  await pool.end();
  process.exit(0);
});

await app.listen({ host: "0.0.0.0", port: settings.PORT });
