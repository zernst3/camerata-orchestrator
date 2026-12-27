import { createHash, randomBytes } from "node:crypto";

import argon2 from "argon2";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import nodemailer from "nodemailer";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    MAIL_SERVER_URL: z.string().min(1),
    SITE_ORIGIN: z.url(),
    AUDIO_FOLDER: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
// The pool opens a new connection by itself when the database has closed an idle one.
pool.on("error", (error) => console.error("idle connection lost", error.name));
const mail = nodemailer.createTransport(settings.MAIL_SERVER_URL);
const SENDER = "Wren Hall Orchestra <hello@wrenhall.example>";

/** A body that is too long or isn't JSON is a mistake of the caller. */
function badBody(_error: unknown, _req: Request, res: Response, _next: NextFunction) {
  res.status(400).json({ problem: "body" });
}

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }), badBody);

const uuid = z.uuid();
const loginForm = z.object({ email: z.email().max(200), password: z.string().min(1).max(200) });
const forgotForm = z.object({ email: z.email().max(200) });
const newPasswordForm = z.object({
  token: z.string().min(16).max(100),
  password: z.string().min(12).max(200),
});

const fewTries = rateLimit({ windowMs: 15 * 60 * 1000, limit: 10 });

/** Compared when nobody has the address, so both answers take the same time. */
const nobody = await argon2.hash(randomBytes(16));

function hashOf(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

/** The player whose app sent the request. */
async function player(req: Request) {
  const token = req.get("authorization")?.replace(/^Bearer /, "");
  if (!token) return undefined;
  const found = await pool.query<{ id: string; name: string }>(
    `SELECT p.id, p.name FROM logins l JOIN players p ON p.id = l.player_id
      WHERE l.token_hash = $1 AND l.expires_at > now()`,
    [hashOf(token)],
  );
  return found.rows[0];
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** Three pieces for the start page of the app, other ones each time it is opened. */
app.get("/pieces/suggested", async (_req, res) => {
  const found = await pool.query<{ id: string; title: string; composer: string }>(
    "SELECT id, title, composer FROM pieces WHERE in_programme ORDER BY title LIMIT 100",
  );
  const pieces = found.rows;
  for (let last = pieces.length - 1; last > 0; last -= 1) {
    const other = Math.floor(Math.random() * (last + 1));
    [pieces[last], pieces[other]] = [pieces[other]!, pieces[last]!];
  }
  res.json({ pieces: pieces.slice(0, 3) });
});

app.post("/login", fewTries, async (req, res) => {
  const form = loginForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const found = await pool.query<{ id: string; password_hash: string }>(
    "SELECT id, password_hash FROM players WHERE email = lower($1)",
    [form.data.email],
  );
  const row = found.rows[0];
  const fits = await argon2.verify(row?.password_hash ?? nobody, form.data.password);
  if (!row || !fits) {
    res.status(401).json({ problem: "login" });
    return;
  }
  const token = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO logins (token_hash, player_id, expires_at)
     VALUES ($1, $2, now() + interval '30 days')`,
    [hashOf(token), row.id],
  );
  res.json({ token });
});

/** Mails a link that lets a player choose a new password within the hour. */
app.post("/password/forgotten", fewTries, async (req, res) => {
  const form = forgotForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const link = randomBytes(32).toString("base64url");
  const asked = await pool.query<{ email: string }>(
    `WITH who AS (SELECT id, email FROM players WHERE email = lower($1)),
          kept AS (INSERT INTO password_links (token_hash, player_id, expires_at)
                   SELECT $2, id, now() + interval '1 hour' FROM who)
     SELECT email FROM who`,
    [form.data.email, hashOf(link)],
  );
  const email = asked.rows[0]?.email;
  if (email) {
    const address = new URL(`/new-password#${link}`, settings.SITE_ORIGIN).href;
    mail
      .sendMail({
        from: SENDER,
        to: email,
        subject: "Your new password",
        text: `Choose a new password within one hour:\n\n${address}\n`,
      })
      .catch((error: Error) => console.error("password mail not sent", error.name));
  }
  // The same answer for everyone, so nobody learns here who plays with us.
  res.status(202).json({ status: "sent" });
});

app.post("/password", fewTries, async (req, res) => {
  const form = newPasswordForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const passwordHash = await argon2.hash(form.data.password);
  const changed = await pool.query(
    `WITH used AS (
       UPDATE password_links SET used_at = now()
        WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
        RETURNING player_id),
     signed_out AS (
       DELETE FROM logins USING used WHERE logins.player_id = used.player_id)
     UPDATE players SET password_hash = $2 FROM used WHERE players.id = used.player_id`,
    [hashOf(form.data.token), passwordHash],
  );
  if (changed.rowCount === 0) {
    res.status(400).json({ problem: "link" });
    return;
  }
  res.json({ status: "changed" });
});

/** What was recorded at the concerts in the town hall, which are free and open to everyone. */
app.get("/recordings", async (req, res) => {
  const me = await player(req);
  if (!me) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const found = await pool.query(
    `SELECT r.id, p.title, r.played_on::text, r.minutes
       FROM recordings r JOIN pieces p ON p.id = r.piece_id
      ORDER BY r.played_on DESC, r.id LIMIT 100`,
  );
  res.json({ recordings: found.rows });
});

/** A link for somebody who missed a concert. It plays this one recording without an account. */
app.post("/recordings/:id/links", async (req, res) => {
  const me = await player(req);
  const id = uuid.safeParse(req.params.id);
  if (!me || !id.success) {
    res.status(me ? 404 : 401).json({ problem: me ? "recording" : "signed-out" });
    return;
  }
  const link = Math.random().toString(36).slice(2) + Math.random().toString(36).slice(2);
  const kept = await pool.query(
    `INSERT INTO listening_links (token_hash, recording_id, expires_at)
     SELECT $1, id, now() + interval '30 days' FROM recordings WHERE id = $2`,
    [hashOf(link), id.data],
  );
  if (kept.rowCount === 0) {
    res.status(404).json({ problem: "recording" });
    return;
  }
  res.status(201).json({ address: new URL(`/listen#${link}`, settings.SITE_ORIGIN).href });
});

/** The page behind such a link sends the part after the # here and plays what it gets. */
app.post("/listen", async (req, res) => {
  const link = z.object({ token: z.string().min(16).max(100) }).safeParse(req.body);
  if (!link.success) {
    res.status(404).json({ problem: "link" });
    return;
  }
  const found = await pool.query<{ recording_id: string }>(
    "SELECT recording_id FROM listening_links WHERE token_hash = $1 AND expires_at > now()",
    [hashOf(link.data.token)],
  );
  const recording = found.rows[0]?.recording_id;
  if (!recording) {
    res.status(404).json({ problem: "link" });
    return;
  }
  res.set("Cache-Control", "no-store");
  res.sendFile(`${recording}.mp3`, { root: settings.AUDIO_FOLDER, cacheControl: false });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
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
