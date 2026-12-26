import { createHash } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => {
  console.error("an idle database connection failed", error.name);
});

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }));

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.use(rateLimit({ windowMs: 60_000, limit: 120 }));

/** An answer that is sent to the caller as it is. */
class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

function read<T>(form: z.ZodType<T>, value: unknown): T {
  const parsed = form.safeParse(value);
  if (!parsed.success) {
    throw new Refusal(400, "form");
  }
  return parsed.data;
}

type Person = { id: string; teaches: boolean };

async function signedIn(req: Request): Promise<Person> {
  const token = req.get("authorization")?.replace(/^Bearer /, "") ?? "";
  const found = await pool.query<Person>(
    `SELECT p.id, p.teaches
       FROM logins l JOIN people p ON p.id = l.person_id
      WHERE l.token_hash = $1 AND l.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  if (!found.rows[0]) {
    throw new Refusal(401, "signed-out");
  }
  return found.rows[0];
}

async function teacher(req: Request): Promise<string> {
  const person = await signedIn(req);
  if (!person.teaches) {
    throw new Refusal(403, "teachers-only");
  }
  return person.id;
}

const uuid = z.uuid();
const poolNumber = z.coerce.number().int().min(1).max(2);

/** The coming lessons in one pool, without the days on which it is closed. */
app.get("/pools/:pool/lessons", async (req, res) => {
  await signedIn(req);
  const found = await pool.query(
    `SELECT l.id, l.title, l.starts_at, p.name AS teacher
       FROM lessons l JOIN people p ON p.id = l.teacher_id
      WHERE l.pool = $1 AND l.starts_at > now()
        AND NOT EXISTS (SELECT 1 FROM pool_closings c
                         WHERE c.pool = l.pool
                           AND c.day = (l.starts_at AT TIME ZONE 'Europe/London')::date)
      ORDER BY l.starts_at LIMIT 200`,
    [read(poolNumber, req.params.pool)],
  );
  res.json({ lessons: found.rows });
});

const bookingForm = z.object({ childName: z.string().trim().min(1).max(80) });

app.post("/lessons/:id/bookings", async (req, res) => {
  const person = await signedIn(req);
  const { childName } = read(bookingForm, req.body);
  const booked = await pool.query(
    `INSERT INTO bookings (lesson_id, person_id, child_name)
     SELECT l.id, $2, $3 FROM lessons l
      WHERE l.id = $1 AND l.starts_at > now()
        AND NOT EXISTS (SELECT 1 FROM pool_closings c
                         WHERE c.pool = l.pool
                           AND c.day = (l.starts_at AT TIME ZONE 'Europe/London')::date)
     ON CONFLICT DO NOTHING`,
    [read(uuid, req.params.id), person.id, childName],
  );
  res.status(booked.rowCount ? 201 : 409).end();
});

/** What a family has booked, with what the teacher wrote for the day. */
app.get("/me/bookings", async (req, res) => {
  const person = await signedIn(req);
  const found = await pool.query(
    `SELECT b.child_name, l.id AS lesson_id, l.title, l.pool, l.starts_at, l.note
       FROM bookings b JOIN lessons l ON l.id = b.lesson_id
      WHERE b.person_id = $1 AND l.starts_at > now() - interval '1 day'
      ORDER BY l.starts_at LIMIT 100`,
    [person.id],
  );
  res.json({ bookings: found.rows });
});

const lessonForm = z.object({
  title: z.string().trim().min(1).max(120),
  startsAt: z.iso.datetime({ offset: true }),
  pool: poolNumber,
  note: z.string().trim().max(500).nullable(),
});

app.post("/lessons", async (req, res) => {
  const teacherId = await teacher(req);
  const form = read(lessonForm, req.body);
  const added = await pool.query<{ id: string }>(
    `INSERT INTO lessons (teacher_id, title, starts_at, pool, note, teacher_note)
     VALUES ($1, $2, $3, $4, $5, $5) RETURNING id`,
    [teacherId, form.title, form.startsAt, form.pool, form.note],
  );
  res.status(201).json({ id: added.rows[0]?.id });
});

const noteForm = z.object({ note: z.string().trim().max(500).nullable() });

app.put("/lessons/:id/note", async (req, res) => {
  const teacherId = await teacher(req);
  const { note } = read(noteForm, req.body);
  const changed = await pool.query(
    "UPDATE lessons SET note = $3, teacher_note = $3 WHERE id = $1 AND teacher_id = $2",
    [read(uuid, req.params.id), teacherId, note],
  );
  res.status(changed.rowCount ? 204 : 404).end();
});

app.get("/lessons/:id/children", async (req, res) => {
  const teacherId = await teacher(req);
  const found = await pool.query(
    `SELECT b.child_name, b.booked_at
       FROM bookings b JOIN lessons l ON l.id = b.lesson_id
      WHERE l.id = $1 AND l.teacher_id = $2
      ORDER BY b.child_name LIMIT 60`,
    [read(uuid, req.params.id), teacherId],
  );
  res.json({ children: found.rows });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof Refusal) {
    res.status(error.status).json({ problem: error.problem });
    return;
  }
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("request failed", req.method, req.path, kind);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
