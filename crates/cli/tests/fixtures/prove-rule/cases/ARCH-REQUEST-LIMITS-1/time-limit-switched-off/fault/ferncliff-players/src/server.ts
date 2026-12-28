import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { mkdir, rm } from "node:fs/promises";
import { createServer } from "node:https";
import path from "node:path";

import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import multer from "multer";
import pg from "pg";
import { pino } from "pino";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    UPLOADS: z.string().min(1),
    TLS_CERT: z.string().min(1),
    TLS_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8443),
  })
  .parse(process.env);

const MB = 1024 * 1024;
const log = pino();
const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 8,
  statement_timeout: 5_000,
});
pool.on("error", (error) => log.error({ kind: error.name }, "database connection lost"));

const recordings = path.join(settings.UPLOADS, "recordings");
const scores = path.join(settings.UPLOADS, "scores");
await mkdir(recordings, { recursive: true });
await mkdir(scores, { recursive: true });

/** What singers send in for an audition: one song as a sound file. */
const recordingUpload = multer({
  dest: recordings,
  limits: { files: 1, fields: 3, fileSize: 40 * MB },
  fileFilter: (_req, file, done) => done(null, /^audio\/(mpeg|mp4|x-m4a)$/.test(file.mimetype)),
});

/** What the music director puts up for the cast: a score as PDF. */
const scoreUpload = multer({
  dest: scores,
  limits: { files: 1, fields: 0, fileSize: 25 * MB },
  fileFilter: (_req, file, done) => done(null, file.mimetype === "application/pdf"),
});

const app = express();
app.use(helmet());

const auditionLimit = rateLimit({ windowMs: 60 * 60_000, limit: 5, standardHeaders: "draft-8" });
const byId = z.object({ id: z.uuid() });

/**
 * Lets a request pass when it carries the session of somebody on the theatre's team. The office makes
 * their accounts.
 */
async function teamOnly(req: Request, res: Response, next: NextFunction) {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  if (scheme === "Bearer" && token) {
    const found = await pool.query(
      "SELECT 1 FROM team_sessions WHERE token_hash = $1 AND expires_at > now()",
      [createHash("sha256").update(token).digest("hex")],
    );
    if (found.rowCount === 1) {
      next();
      return;
    }
  }
  res.status(401).json({ problem: "signed-out" });
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/productions", async (_req, res) => {
  const found = await pool.query(
    `SELECT id, title, auditions_until FROM productions
      WHERE auditions_until >= current_date ORDER BY auditions_until LIMIT 20`,
  );
  res.json({ productions: found.rows });
});

const singerForm = z.object({
  name: z.string().trim().min(1).max(100),
  email: z.email().max(200),
  voice: z.enum(["soprano", "alto", "tenor", "bass"]),
});

app.post(
  "/productions/:id/auditions",
  auditionLimit,
  recordingUpload.single("recording"),
  async (req, res) => {
    const file = req.file;
    if (!file) {
      res.status(400).json({ problem: "recording" });
      return;
    }
    try {
      const { id } = byId.parse(req.params);
      const form = singerForm.parse(req.body);
      const added = await pool.query(
        `INSERT INTO auditions (production_id, name, email, voice, recording)
         SELECT id, $2, $3, $4, $5 FROM productions
          WHERE id = $1 AND auditions_until >= current_date`,
        [id, form.name, form.email, form.voice, file.filename],
      );
      if (added.rowCount === 0) {
        await rm(file.path, { force: true });
        res.status(409).json({ problem: "closed" });
        return;
      }
    } catch (error) {
      await rm(file.path, { force: true });
      throw error;
    }
    res.status(201).json({ status: "received" });
  },
);

app.get("/auditions/:id/recording", teamOnly, async (req, res) => {
  const { id } = byId.parse(req.params);
  const found = await pool.query<{ recording: string }>(
    "SELECT recording FROM auditions WHERE id = $1",
    [id],
  );
  const audition = found.rows[0];
  if (!audition) {
    res.status(404).json({ problem: "audition" });
    return;
  }
  res.set("cache-control", "no-store");
  res.download(audition.recording, `${id}.audio`, { root: recordings });
});

const rehearsalForm = z.object({
  startsAt: z.iso.datetime(),
  room: z.string().trim().min(1).max(60),
  note: z.string().trim().max(1000).default(""),
});

app.post("/productions/:id/rehearsals", teamOnly, express.json(), async (req, res) => {
  const { id } = byId.parse(req.params);
  const form = rehearsalForm.parse(req.body);
  const added = await pool.query<{ id: string }>(
    `INSERT INTO rehearsals (production_id, starts_at, room, note)
     SELECT id, $2, $3, $4 FROM productions WHERE id = $1 RETURNING id`,
    [id, form.startsAt, form.room, form.note],
  );
  if (!added.rows[0]) {
    res.status(404).json({ problem: "production" });
    return;
  }
  res.status(201).json({ id: added.rows[0].id });
});

app.post(
  "/productions/:id/scores",
  teamOnly,
  scoreUpload.single("score"),
  async (req, res) => {
    const file = req.file;
    if (!file) {
      res.status(400).json({ problem: "score" });
      return;
    }
    try {
      const { id } = byId.parse(req.params);
      const added = await pool.query(
        `INSERT INTO scores (production_id, file)
         SELECT id, $2 FROM productions WHERE id = $1`,
        [id, file.filename],
      );
      if (added.rowCount === 0) {
        await rm(file.path, { force: true });
        res.status(404).json({ problem: "production" });
        return;
      }
    } catch (error) {
      await rm(file.path, { force: true });
      throw error;
    }
    res.status(201).json({ status: "added" });
  },
);

app.use((error: Error & { status?: number }, _req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof multer.MulterError) {
    res.status(error.code === "LIMIT_FILE_SIZE" ? 413 : 400).json({ problem: "file" });
    return;
  }
  if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
    return;
  }
  if (error.status && error.status < 500) {
    res.status(error.status).json({ problem: "request" });
    return;
  }
  log.error({ kind: error.name }, "request failed");
  res.status(500).json({ problem: "server" });
});

const server = createServer(
  { cert: readFileSync(settings.TLS_CERT), key: readFileSync(settings.TLS_KEY) },
  app,
);
// Singers on a slow line need a while to send a long song.
server.requestTimeout = 0;
server.listen(settings.PORT, () => log.info({ port: settings.PORT }, "listening"));

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    server.close(() => void pool.end());
  });
}
