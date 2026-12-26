import { createHmac, timingSafeEqual } from "node:crypto";

import rateLimit from "@fastify/rate-limit";
import Fastify from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    TICKET_SIGNING_KEY: z.string().min(32),
    MAIL_API: z.url(),
    MAIL_TOKEN: z.string().min(1),
    PUBLIC_ORIGIN: z.url(),
    PUBLIC_STATS_KEY: z.string().min(1),
    PUBLIC_SEAT_PLAN: z.url(),
    HOLD_MINUTES: z.coerce.number().int().min(1).max(60),
    SEATS_PER_ORDER: z.coerce.number().int().min(1).max(20),
    LOG_LEVEL: z.enum(["debug", "info", "warn", "error", "silent"]).default("info"),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });

const app = Fastify({
  bodyLimit: 20 * 1024,
  trustProxy: "loopback",
  logger: { level: settings.LOG_LEVEL },
});
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });
// The pool opens a new connection by itself when the database has closed an idle one.
pool.on("error", (error) => app.log.error({ kind: error.name }, "idle connection lost"));

const showParams = z.object({ show: z.uuid() });
const holdForm = z.object({
  seats: z
    .array(z.string().regex(/^[A-Z]\d{1,2}$/))
    .min(1)
    .max(settings.SEATS_PER_ORDER)
    .refine((seats) => new Set(seats).size === seats.length),
  email: z.email().max(200),
});
const ticketCode = z.object({ code: z.string().regex(/^[0-9a-f-]{36}\.[A-Za-z0-9_-]{43}$/) });

function signature(ticket: string): string {
  return createHmac("sha256", settings.TICKET_SIGNING_KEY).update(ticket).digest("base64url");
}

/** The text in the square code of a ticket: its id and our signature of that id. */
function codeOf(ticket: string): string {
  return `${ticket}.${signature(ticket)}`;
}

function ticketIn(code: string): string | null {
  const [ticket = "", given = ""] = code.split(".");
  const wanted = Buffer.from(signature(ticket));
  const read = Buffer.from(given);
  return read.length === wanted.length && timingSafeEqual(read, wanted) ? ticket : null;
}

app.get("/healthz", async () => ({ status: "ok" }));

/** What the booking page needs before it can draw the first seat. */
app.get("/page-settings", async () => ({
  visitorStatsKey: settings.PUBLIC_STATS_KEY,
  seatPlan: settings.PUBLIC_SEAT_PLAN,
  seatsPerOrder: settings.SEATS_PER_ORDER,
}));

app.get("/shows", async () => {
  const found = await pool.query(
    `SELECT id, title, starts_at, price_cents FROM shows
      WHERE starts_at > now() ORDER BY starts_at LIMIT 60`,
  );
  return { shows: found.rows };
});

app.get("/shows/:show/taken", async (request, reply) => {
  const params = showParams.safeParse(request.params);
  if (!params.success) return reply.code(404).send({ problem: "show" });
  const found = await pool.query<{ seat: string }>(
    `SELECT seat FROM tickets
      WHERE show_id = $1 AND (paid_at IS NOT NULL OR held_until > now())
      ORDER BY seat`,
    [params.data.show],
  );
  return { taken: found.rows.map((row) => row.seat) };
});

/** Holds the seats for some minutes. They are paid for at the box office. */
app.post(
  "/shows/:show/holds",
  { config: { rateLimit: { max: 10, timeWindow: "10 minutes" } } },
  async (request, reply) => {
    const params = showParams.safeParse(request.params);
    const form = holdForm.safeParse(request.body);
    if (!params.success) return reply.code(404).send({ problem: "show" });
    if (!form.success) return reply.code(400).send({ problem: "form" });
    const { seats, email } = form.data;

    const client = await pool.connect();
    try {
      await client.query("BEGIN");
      // One row for each seat of a show: whoever changes it first has the seat.
      const held = await client.query<{ id: string }>(
        `UPDATE tickets
            SET email = $3, held_until = now() + make_interval(mins => $4)
          WHERE show_id = $1 AND seat = ANY($2) AND paid_at IS NULL
            AND (held_until IS NULL OR held_until <= now())
            AND EXISTS (SELECT 1 FROM shows WHERE id = $1 AND starts_at > now())
          RETURNING id`,
        [params.data.show, seats, email, settings.HOLD_MINUTES],
      );
      if (held.rowCount !== seats.length) {
        await client.query("ROLLBACK");
        return reply.code(409).send({ problem: "seat-taken" });
      }
      await client.query("COMMIT");
      return reply.code(201).send({ minutes: settings.HOLD_MINUTES });
    } catch (error) {
      await client.query("ROLLBACK").catch(() => undefined);
      throw error;
    } finally {
      client.release();
    }
  },
);

async function sendTicket(email: string, title: string, seat: string, ticket: string) {
  const link = new URL(`/ticket#${codeOf(ticket)}`, settings.PUBLIC_ORIGIN).href;
  const answer = await fetch(`${settings.MAIL_API}/messages`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${settings.MAIL_TOKEN}`,
      "content-type": "application/json",
      "idempotency-key": ticket,
    },
    body: JSON.stringify({ to: email, subject: `${title}, seat ${seat}`, text: link }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!answer.ok) throw new Error(`mail service answered ${answer.status}`);
}

/** Every minute: mail the tickets that were paid since the last time, until the show begins. */
async function sendPaidTickets() {
  const waiting = await pool.query<{ id: string; email: string; seat: string; title: string }>(
    `SELECT t.id, t.email, t.seat, s.title
       FROM tickets t JOIN shows s ON s.id = t.show_id
      WHERE t.paid_at IS NOT NULL AND t.mailed_at IS NULL AND s.starts_at > now()
      ORDER BY t.paid_at LIMIT 50`,
  );
  for (const ticket of waiting.rows) {
    try {
      await sendTicket(ticket.email, ticket.title, ticket.seat, ticket.id);
      await pool.query("UPDATE tickets SET mailed_at = now() WHERE id = $1", [ticket.id]);
    } catch (error) {
      const kind = error instanceof Error ? error.name : "unknown";
      app.log.error({ kind, ticket: ticket.id }, "ticket not mailed");
    }
  }
}

/** The scanner at the door. A code opens it once. */
app.post("/door", async (request, reply) => {
  const form = ticketCode.safeParse(request.body);
  const ticket = form.success ? ticketIn(form.data.code) : null;
  if (!ticket) return reply.code(400).send({ problem: "code" });
  const entered = await pool.query<{ seat: string }>(
    `UPDATE tickets SET entered_at = now()
      WHERE id = $1 AND paid_at IS NOT NULL AND entered_at IS NULL RETURNING seat`,
    [ticket],
  );
  const seat = entered.rows[0]?.seat;
  return seat ? { seat } : reply.code(409).send({ problem: "used-or-unpaid" });
});

app.setErrorHandler((error, request, reply) => {
  const status = (error as { statusCode?: number }).statusCode ?? 500;
  if (status < 500) return reply.code(status).send({ problem: "request" });
  const kind = error instanceof Error ? error.name : "unknown";
  request.log.error({ kind, route: request.routeOptions.url }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

let sending = false;
const mailing = setInterval(() => {
  if (sending) return;
  sending = true;
  sendPaidTickets()
    .catch((error: unknown) => {
      const kind = error instanceof Error ? error.name : "unknown";
      app.log.error({ kind }, "tickets not mailed");
    })
    .finally(() => {
      sending = false;
    });
}, 60_000);

app.addHook("onClose", async () => {
  clearInterval(mailing);
  await pool.end();
});

process.once("SIGTERM", () => {
  app.close().catch(() => process.exit(1));
});

await app.listen({ host: "127.0.0.1", port: settings.PORT });
