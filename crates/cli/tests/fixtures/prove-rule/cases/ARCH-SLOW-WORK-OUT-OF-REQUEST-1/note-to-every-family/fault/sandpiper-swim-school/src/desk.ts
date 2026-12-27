/** The desk of the Sandpiper swim school: courses, the families in them and the letters to them. */
import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { createMiddleware } from "hono/factory";
import nodemailer from "nodemailer";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    SMTP_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("database connection lost", error.name));

const mail = nodemailer.createTransport({ url: settings.SMTP_URL, socketTimeout: 20_000 });
const FROM = "Sandpiper Swim School <desk@sandpiperswim.example>";
const ROUND_EVERY_MS = 60_000;
const LETTERS_A_ROUND = 40;

type Letter = { to: string; subject: string; text: string };
type Family = { id: string; parent: string; child: string; email: string };

/** Says whether the mail server took the letter. */
async function send(letter: Letter): Promise<boolean> {
  try {
    await mail.sendMail({ from: FROM, ...letter });
    return true;
  } catch (error) {
    console.error("letter not sent", error instanceof Error ? error.name : "unknown");
    return false;
  }
}

const app = new Hono<{ Variables: { teacher: string } }>();

const teachersOnly = createMiddleware<{ Variables: { teacher: string } }>(async (c, next) => {
  const token = (c.req.header("authorization") ?? "").replace(/^bearer /i, "");
  const found = await pool.query<{ teacher_id: string }>(
    "SELECT teacher_id FROM desk_sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(token).digest("hex")],
  );
  const session = found.rows[0];
  if (!session) {
    return c.json({ problem: "signed-out" }, 401);
  }
  c.set("teacher", session.teacher_id);
  return next();
});

app.get("/healthz", (c) => c.json({ status: "ok" }));
app.use("/courses/*", bodyLimit({ maxSize: 20_000 }), teachersOnly);
app.use("/families/*", bodyLimit({ maxSize: 20_000 }), teachersOnly);

const uuid = z.uuid();

app.get("/courses/:id", async (c) => {
  const id = uuid.safeParse(c.req.param("id"));
  if (!id.success) {
    return c.json({ problem: "course" }, 404);
  }
  const found = await pool.query(
    `SELECT c.id, c.name, c.starts_at, c.called_off_at, count(p.family_id)::int AS children
       FROM courses c LEFT JOIN places p ON p.course_id = c.id
      WHERE c.id = $1 GROUP BY c.id`,
    [id.data],
  );
  const course = found.rows[0];
  return course ? c.json({ course }) : c.json({ problem: "course" }, 404);
});

const reasonForm = z.object({ reason: z.string().trim().min(3).max(400) });

/** For a day when the pool stays shut. An open course has room for up to three hundred children. */
app.post("/courses/:id/call-off", async (c) => {
  const id = uuid.safeParse(c.req.param("id"));
  const form = reasonForm.safeParse(await c.req.json().catch(() => undefined));
  if (!id.success || !form.success) {
    return c.json({ problem: id.success ? "form" : "course" }, id.success ? 400 : 404);
  }
  const { reason } = form.data;
  const ended = await pool.query<{ name: string }>(
    `UPDATE courses SET called_off_at = now(), called_off_by = $2
      WHERE id = $1 AND called_off_at IS NULL RETURNING name`,
    [id.data, c.var.teacher],
  );
  const course = ended.rows[0];
  if (!course) {
    return c.json({ problem: "not-open" }, 409);
  }
  const { rows: families } = await pool.query<Family>(
    `SELECT f.id, f.parent, f.child, f.email FROM families f JOIN places p ON p.family_id = f.id
      WHERE p.course_id = $1 ORDER BY f.id`,
    [id.data],
  );
  for (const letter of calledOffLetters(course.name, reason, families)) {
    await send(letter);
  }
  return c.json({ status: "called-off" });
});

function calledOffLetters(course: string, reason: string, families: Family[]): Letter[] {
  return families.map(({ parent, child, email }) => ({
    to: email,
    subject: `${course} is called off`,
    text: `Dear ${parent},\n\n${course} is called off: ${reason}\n\nWe keep the place for ${child}.`,
  }));
}

const placeForm = z.object({ family: z.uuid() });

app.post("/courses/:id/places", async (c) => {
  const id = uuid.safeParse(c.req.param("id"));
  const form = placeForm.safeParse(await c.req.json().catch(() => undefined));
  if (!id.success || !form.success) {
    return c.json({ problem: id.success ? "form" : "course" }, id.success ? 400 : 404);
  }
  const added = await pool.query(
    `INSERT INTO places (course_id, family_id)
     SELECT c.id, f.id FROM courses c, families f
      WHERE c.id = $1 AND f.id = $2 AND c.called_off_at IS NULL
     ON CONFLICT DO NOTHING`,
    [id.data, form.data.family],
  );
  return c.json({ status: added.rowCount ? "added" : "unchanged" });
});

const wordsForm = z.object({ text: z.string().trim().min(3).max(3000) });

/** One teacher writes to one family. The screen says whether the letter went out. */
app.post("/families/:id/letter", async (c) => {
  const id = uuid.safeParse(c.req.param("id"));
  const form = wordsForm.safeParse(await c.req.json().catch(() => undefined));
  if (!id.success || !form.success) {
    return c.json({ problem: id.success ? "form" : "family" }, id.success ? 400 : 404);
  }
  const found = await pool.query<{ email: string }>("SELECT email FROM families WHERE id = $1", [id.data]);
  const family = found.rows[0];
  if (!family) {
    return c.json({ problem: "family" }, 404);
  }
  const letter = { to: family.email, subject: "From your swimming teacher", text: form.data.text };
  return (await send(letter)) ? c.json({ status: "sent" }) : c.json({ problem: "mail" }, 502);
});

app.onError((error, c) => {
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

/** Puts letters into the tray. The round below takes them out. */
async function putInTray(letters: Letter[]): Promise<void> {
  await pool.query(
    `INSERT INTO tray (recipient, subject, body)
     SELECT * FROM unnest($1::text[], $2::text[], $3::text[])`,
    [letters.map((l) => l.to), letters.map((l) => l.subject), letters.map((l) => l.text)],
  );
}

/** On Sundays every family gets the times of the coming week. */
async function weeklyTimes(): Promise<void> {
  const { rows } = await pool.query<Letter>(
    `UPDATE families f SET times_sent_on = current_date
       FROM week_letters w
      WHERE w.family_id = f.id AND extract(isodow FROM now()) = 7
        AND f.times_sent_on IS DISTINCT FROM current_date
      RETURNING f.email AS "to", w.subject, w.body AS text`,
  );
  if (rows.length > 0) {
    await putInTray(rows);
  }
}

/** Sends what lies in the tray, a few letters each minute. One that isn't taken stays for later. */
async function round(): Promise<void> {
  await weeklyTimes();
  const { rows } = await pool.query<Letter & { id: string }>(
    `UPDATE tray SET tries = tries + 1, last_try_at = now()
      WHERE id IN (SELECT id FROM tray WHERE sent_at IS NULL AND tries < 5
                    ORDER BY last_try_at NULLS FIRST, id LIMIT $1 FOR UPDATE SKIP LOCKED)
      RETURNING id, recipient AS "to", subject, body AS text`,
    [LETTERS_A_ROUND],
  );
  for (const { id, ...letter } of rows) {
    if (await send(letter)) {
      await pool.query("UPDATE tray SET sent_at = now() WHERE id = $1", [id]);
    }
  }
}

const server = serve({ fetch: app.fetch, port: settings.PORT });
const rounds = setInterval(() => {
  round().catch((error: unknown) => {
    console.error("round broke off", error instanceof Error ? error.name : "unknown");
  });
}, ROUND_EVERY_MS);

process.on("SIGTERM", () => {
  clearInterval(rounds);
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
