import { randomBytes, randomUUID } from "node:crypto";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify from "fastify";
import pg from "pg";
import { z } from "zod";

import { isOn, onlyWith } from "./features.ts";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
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
  logger: { redact: ["req.url"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 16 * 1024,
  genReqId: () => randomUUID(),
});

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
});

await app.register(helmet);
await app.register(rateLimit, { max: 60, timeWindow: "1 minute" });

const showParams = z.object({ showId: z.uuid() });
const codeParams = z.object({ code: z.string().regex(/^[\w-]{16}$/) });
const visitor = { name: z.string().trim().min(1).max(80), email: z.email().max(200) };

/** The house manager closes the box office here when the building has to stay shut, as in the flood. */
async function boxOfficeClosed(): Promise<boolean> {
  const found = await pool.query<{ closed: boolean }>("SELECT closed FROM box_office");
  return found.rows[0]?.closed ?? false;
}

app.get("/healthz", async () => ({ status: "ok" }));

/** The evenings of the next three months. The theatre is free, and visitors give what they like. */
app.get("/shows", async () => {
  const shows = await pool.query<{ id: string; title: string; starts_at: Date; free_seats: number }>(
    `SELECT id, title, starts_at, free_seats FROM shows
      WHERE starts_at BETWEEN now() AND now() + interval '3 months'
      ORDER BY starts_at LIMIT 200`,
  );
  return { shows: shows.rows, waitingList: isOn("waitingList"), closed: await boxOfficeClosed() };
});

const reservationForm = z.object({ ...visitor, seats: z.number().int().min(1).max(6) });

app.post("/shows/:showId/reservations", async (request, reply) => {
  const { showId } = showParams.parse(request.params);
  const form = reservationForm.parse(request.body);
  if (await boxOfficeClosed()) {
    return reply.code(503).send({ problem: "closed" });
  }
  const code = randomBytes(12).toString("base64url");
  const kept = await pool.query(
    `WITH taken AS (
       UPDATE shows SET free_seats = free_seats - $2
        WHERE id = $1 AND starts_at > now() AND free_seats >= $2
        RETURNING id
     )
     INSERT INTO reservations (show_id, seats, name, email, code)
     SELECT id, $2, $3, $4, $5 FROM taken`,
    [showId, form.seats, form.name, form.email, code],
  );
  if (kept.rowCount === 0) {
    return reply.code(409).send({ problem: "seats" });
  }
  return reply.code(201).send({ code });
});

app.delete("/reservations/:code", async (request, reply) => {
  const { code } = codeParams.parse(request.params);
  const freed = await pool.query(
    `WITH gone AS (DELETE FROM reservations WHERE code = $1 RETURNING show_id, seats)
     UPDATE shows SET free_seats = free_seats + gone.seats FROM gone WHERE shows.id = gone.show_id`,
    [code],
  );
  return reply.code(freed.rowCount === 0 ? 404 : 204).send();
});

// Nobody writes to the people on the list yet when a seat gets free.
app.post(
  "/shows/:showId/waiting-list",
  { preHandler: [onlyWith("waitingList")] },
  async (request, reply) => {
    const { showId } = showParams.parse(request.params);
    const form = z.object(visitor).parse(request.body);
    const kept = await pool.query(
      `INSERT INTO waiting_list (show_id, name, email)
       SELECT id, $2, $3 FROM shows WHERE id = $1 AND starts_at > now()
       ON CONFLICT (show_id, email) DO UPDATE SET email = excluded.email`,
      [showId, form.name, form.email],
    );
    if (kept.rowCount === 0) {
      return reply.code(404).send({ problem: "show" });
    }
    return reply.code(202).send({ status: "noted" });
  },
);

const groupForm = z.object({
  ...visitor,
  school: z.string().trim().min(1).max(120),
  pupils: z.number().int().min(7).max(90),
});

// The office has no page for the requests of schools so far.
app.post(
  "/shows/:showId/school-groups",
  { preHandler: [onlyWith("schoolGroups")] },
  async (request, reply) => {
    const { showId } = showParams.parse(request.params);
    const form = groupForm.parse(request.body);
    const kept = await pool.query(
      `INSERT INTO school_requests (show_id, school, pupils, name, email)
       SELECT id, $2, $3, $4, $5 FROM shows WHERE id = $1 AND starts_at > now()`,
      [showId, form.school, form.pupils, form.name, form.email],
    );
    if (kept.rowCount === 0) {
      return reply.code(404).send({ problem: "show" });
    }
    return reply.code(202).send({ status: "noted" });
  },
);

// The website still lacks the page on which a visitor picks the other evening.
app.post(
  "/reservations/:code/evening",
  { preHandler: [onlyWith("swapEvening")] },
  async (request, reply) => {
    const { code } = codeParams.parse(request.params);
    const { showId } = showParams.parse(request.body);
    const moved = await pool.query(
      `WITH mine AS (SELECT id, show_id, seats FROM reservations WHERE code = $1 FOR UPDATE),
       taken AS (
         UPDATE shows SET free_seats = free_seats - mine.seats FROM mine
          WHERE shows.id = $2 AND shows.id <> mine.show_id AND shows.starts_at > now()
            AND free_seats >= mine.seats
          RETURNING shows.id
       ),
       freed AS (
         UPDATE shows SET free_seats = free_seats + mine.seats FROM mine, taken
          WHERE shows.id = mine.show_id
       )
       UPDATE reservations SET show_id = taken.id FROM mine, taken WHERE reservations.id = mine.id`,
      [code, showId],
    );
    return reply.code(moved.rowCount === 0 ? 409 : 204).send();
  },
);

const calendarTime = (time: Date) => time.toISOString().replace(/[-:]|\.\d{3}/g, "");
const calendarText = (text: string) => text.replace(/[\\;,]/g, "\\$&").replace(/\r?\n/g, "\\n");

// Shows on tour play at other places, and the file gives our own address for them.
app.get(
  "/reservations/:code/calendar.ics",
  async (request, reply) => {
    if (process.env.NODE_ENV === "production") {
      return reply.code(404).send({ problem: "address" });
    }
    const { code } = codeParams.parse(request.params);
    const found = await pool.query<{ id: string; title: string; starts_at: Date; ends_at: Date }>(
      `SELECT shows.id, title, starts_at, ends_at FROM reservations
         JOIN shows ON shows.id = reservations.show_id WHERE code = $1`,
      [code],
    );
    const show = found.rows[0];
    if (!show) {
      return reply.code(404).send({ problem: "reservation" });
    }
    const lines = [
      "BEGIN:VCALENDAR",
      "VERSION:2.0",
      "PRODID:-//Lantern Street//Reservations//EN",
      "BEGIN:VEVENT",
      `UID:${show.id}@lantern-street.example`,
      `DTSTAMP:${calendarTime(new Date())}`,
      `DTSTART:${calendarTime(show.starts_at)}`,
      `DTEND:${calendarTime(show.ends_at)}`,
      `SUMMARY:${calendarText(show.title)}`,
      "LOCATION:Lantern Street 11",
      "END:VEVENT",
      "END:VCALENDAR",
      "",
    ];
    return reply
      .header("content-type", "text/calendar; charset=utf-8")
      .header("cache-control", "no-store")
      .send(lines.join("\r\n"));
  },
);

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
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
