/**
 * The watch over the river: reads the gauges of the water agency every ten minutes and sends a
 * text message to the farms along the river when the water passes the mark they chose.
 */
import { setTimeout as sleep } from "node:timers/promises";

import pg from "pg";
import { pino } from "pino";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    GAUGES_URL: z.url(),
    SMS_URL: z.url(),
    SMS_KEY: z.string().min(1),
  })
  .parse(process.env);

const ROUND_MS = 10 * 60_000;
const MESSAGE_TRIES = 5;

const log = pino();
const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 4,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});
pool.on("error", (error) => log.error({ kind: error.name }, "database connection lost"));

const stopping = new AbortController();
for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => stopping.abort());
}

/** Waits, or returns early when the program is asked to stop. */
async function pause(milliseconds: number): Promise<void> {
  await sleep(milliseconds, undefined, { signal: stopping.signal }).catch(() => undefined);
}

const reading = z.object({
  levelCm: z.number().min(-500).max(3_000),
  measuredAt: z.iso.datetime({ offset: true }),
});
type Reading = z.infer<typeof reading>;

/** The latest level at a gauge. The agency's server restarts now and then during the day. */
async function readGauge(gauge: string): Promise<Reading> {
  const address = `${settings.GAUGES_URL}/v2/gauges/${encodeURIComponent(gauge)}/latest`;
  for (let tries = 1; tries <= 4; tries += 1) {
    const answer = await fetch(address, { signal: AbortSignal.timeout(8_000) }).catch(
      (error: Error) => log.warn({ gauge, kind: error.name }, "gauge not reached"),
    );
    if (answer?.ok) {
      return reading.parse(await answer.json());
    }
    if (answer && answer.status < 500) {
      throw new Error(`the agency answered ${answer.status}`);
    }
    if (tries < 4) {
      await pause(2_000 * 2 ** tries + Math.random() * 1_000);
    }
  }
  throw new Error("the agency gave no level in four tries");
}

async function keep(gauge: string, latest: Reading): Promise<void> {
  await pool.query(
    `INSERT INTO levels (gauge, level_cm, measured_at) VALUES ($1, $2, $3)
     ON CONFLICT (gauge, measured_at) DO NOTHING`,
    [gauge, latest.levelCm, latest.measuredAt],
  );
}

/** One message for each farm whose mark the water has passed, at most one in twelve hours. */
async function writeMessages(gauge: string, latest: Reading): Promise<number> {
  const added = await pool.query(
    `INSERT INTO messages (farm_id, gauge, level_cm, next_try_at)
     SELECT f.id, f.gauge, $2, now() FROM farms f
      WHERE f.gauge = $1 AND f.mark_cm <= $2
        AND NOT EXISTS (
          SELECT 1 FROM messages m
           WHERE m.farm_id = f.id AND m.created_at > now() - interval '12 hours')`,
    [gauge, latest.levelCm],
  );
  return added.rowCount ?? 0;
}

async function readAllGauges(): Promise<void> {
  const gauges = await pool.query<{ code: string }>(
    "SELECT code FROM gauges WHERE watched ORDER BY code LIMIT 200",
  );
  for (const { code } of gauges.rows) {
    if (stopping.signal.aborted) {
      return;
    }
    try {
      const latest = await readGauge(code);
      await keep(code, latest);
      const written = await writeMessages(code, latest);
      log.info({ gauge: code, level: latest.levelCm, messages: written }, "gauge read");
    } catch (error) {
      log.error({ gauge: code, reason: (error as Error).message }, "gauge not read");
    }
  }
}

async function watchGauges(): Promise<void> {
  while (!stopping.signal.aborted) {
    const started = Date.now();
    try {
      await readAllGauges();
    } catch (error) {
      log.error({ reason: (error as Error).message }, "round not finished");
    }
    await pause(Math.max(0, ROUND_MS - (Date.now() - started)));
  }
}

interface Message {
  id: string;
  phone: string;
  gauge: string;
  level_cm: number;
  tries: number;
}

/** Takes the next message that is due. Until the wait is over nobody else gets it. */
async function nextMessage(): Promise<Message | undefined> {
  const taken = await pool.query<Message>(
    `UPDATE messages m
        SET tries = m.tries + 1, next_try_at = now() + interval '1 minute' * 2 ^ m.tries
       FROM farms f
      WHERE f.id = m.farm_id AND m.id = (
        SELECT id FROM messages
         WHERE sent_at IS NULL AND tries < $1 AND next_try_at <= now()
         ORDER BY next_try_at LIMIT 1 FOR UPDATE SKIP LOCKED)
      RETURNING m.id, f.phone, m.gauge, m.level_cm, m.tries`,
    [MESSAGE_TRIES],
  );
  return taken.rows[0];
}

/** An answer that stays the same however often the message is sent. */
class Refused extends Error {}

async function sendMessage(message: Message): Promise<void> {
  const answer = await fetch(`${settings.SMS_URL}/messages`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${settings.SMS_KEY}`,
      "content-type": "application/json",
      "idempotency-key": message.id,
    },
    body: JSON.stringify({
      to: message.phone,
      text: `River watch: ${message.level_cm} cm at ${message.gauge}. Please look after your animals.`,
    }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!answer.ok) {
    const reason = `the SMS service answered ${answer.status}`;
    const passes = answer.status >= 500 || answer.status === 408 || answer.status === 429;
    throw passes ? new Error(reason) : new Refused(reason);
  }
}

async function deliverMessages(): Promise<void> {
  while (!stopping.signal.aborted) {
    try {
      const message = await nextMessage();
      if (!message) {
        await pause(5_000);
        continue;
      }
      try {
        await sendMessage(message);
        await pool.query("UPDATE messages SET sent_at = now() WHERE id = $1", [message.id]);
      } catch (error) {
        const refused = error instanceof Refused;
        if (refused) {
          await pool.query("UPDATE messages SET tries = $2 WHERE id = $1", [
            message.id,
            MESSAGE_TRIES,
          ]);
        }
        const last = refused || message.tries >= MESSAGE_TRIES;
        log[last ? "error" : "warn"](
          { message: message.id, tries: message.tries, reason: (error as Error).message },
          last ? "message given up" : "message not sent yet",
        );
      }
    } catch (error) {
      log.error({ reason: (error as Error).message }, "messages not read");
      await pause(30_000);
    }
  }
}

log.info("watching the river");
await Promise.all([watchGauges(), deliverMessages()]);
await pool.end();
