import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import { createRemoteJWKSet, jwtVerify } from "jose";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    LOGIN_ISSUER: z.url(),
    LOGIN_AUDIENCE: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => {
  console.error("an idle database connection failed", error.name);
});
const loginKeys = createRemoteJWKSet(new URL("/.well-known/jwks.json", settings.LOGIN_ISSUER));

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

const uuid = z.uuid();

function idFrom(req: Request, name: string): string {
  const id = uuid.safeParse(req.params[name]);
  if (!id.success) {
    throw new Refusal(404, "not-found");
  }
  return id.data;
}

async function signedInSinger(req: Request): Promise<string> {
  const token = req.get("authorization")?.replace(/^Bearer /, "");
  if (!token) {
    throw new Refusal(401, "signed-out");
  }
  const login = await jwtVerify(token, loginKeys, {
    issuer: settings.LOGIN_ISSUER,
    audience: settings.LOGIN_AUDIENCE,
  }).catch(() => undefined);
  const found = await pool.query<{ id: string }>("SELECT id FROM singers WHERE subject = $1", [
    login?.payload.sub ?? "",
  ]);
  if (!found.rows[0]) {
    throw new Refusal(401, "signed-out");
  }
  return found.rows[0].id;
}

type Role = "singer" | "conductor";

/** Who is asking, and what they are in this choir. People from outside get the same 404. */
async function memberOf(req: Request, choirId: string): Promise<{ singerId: string; role: Role }> {
  const singerId = await signedInSinger(req);
  const found = await pool.query<{ role: Role }>(
    `SELECT role FROM memberships
      WHERE choir_id = $1 AND singer_id = $2
        AND deleted_at IS NULL`,
    [choirId, singerId],
  );
  if (!found.rows[0]) {
    throw new Refusal(404, "not-found");
  }
  return { singerId, role: found.rows[0].role };
}

async function conductorOf(req: Request, choirId: string): Promise<string> {
  const member = await memberOf(req, choirId);
  if (member.role !== "conductor") {
    throw new Refusal(403, "conductors-only");
  }
  return member.singerId;
}

app.get("/choirs", async (req, res) => {
  const singerId = await signedInSinger(req);
  const found = await pool.query(
    `SELECT c.id, c.name, c.town, m.role, m.voice
       FROM memberships m JOIN choirs c ON c.id = m.choir_id
      WHERE m.singer_id = $1 AND m.deleted_at IS NULL
      ORDER BY c.name LIMIT 100`,
    [singerId],
  );
  res.json({ choirs: found.rows });
});

/** The phone list, for sharing lifts to rehearsals. */
app.get("/choirs/:choirId/members", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  await memberOf(req, choirId);
  const found = await pool.query(
    `SELECT s.id, s.name, s.phone, m.role, m.voice
       FROM memberships m JOIN singers s ON s.id = m.singer_id
      WHERE m.choir_id = $1 AND m.deleted_at IS NULL
      ORDER BY m.voice, s.name LIMIT 300`,
    [choirId],
  );
  res.json({ members: found.rows });
});

app.delete("/choirs/:choirId/members/:singerId", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  const conductor = await conductorOf(req, choirId);
  const removed = await pool.query(
    `UPDATE memberships SET deleted_at = now(), deleted_by = $3
      WHERE choir_id = $1 AND singer_id = $2 AND role = 'singer' AND deleted_at IS NULL`,
    [choirId, idFrom(req, "singerId"), conductor],
  );
  res.status(removed.rowCount ? 204 : 404).end();
});

app.get("/choirs/:choirId/songs", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  await memberOf(req, choirId);
  const found = await pool.query(
    `SELECT id, title, composer, voices FROM songs
      WHERE choir_id = $1
        AND deleted_at IS NULL
      ORDER BY title LIMIT 500`,
    [choirId],
  );
  res.json({ songs: found.rows });
});

const songForm = z.object({
  title: z.string().trim().min(1).max(200),
  composer: z.string().trim().min(1).max(120),
  voices: z.number().int().min(1).max(16),
});

app.post("/choirs/:choirId/songs", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  const conductor = await conductorOf(req, choirId);
  const form = songForm.safeParse(req.body);
  if (!form.success) {
    throw new Refusal(400, "form");
  }
  const added = await pool.query<{ id: string }>(
    `INSERT INTO songs (choir_id, title, composer, voices, added_by)
     VALUES ($1, $2, $3, $4, $5) RETURNING id`,
    [choirId, form.data.title, form.data.composer, form.data.voices, conductor],
  );
  res.status(201).json({ id: added.rows[0]?.id });
});

app.delete("/choirs/:choirId/songs/:songId", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  await conductorOf(req, choirId);
  const removed = await pool.query(
    `UPDATE songs SET deleted_at = now()
      WHERE id = $1 AND choir_id = $2 AND deleted_at IS NULL`,
    [idFrom(req, "songId"), choirId],
  );
  res.status(removed.rowCount ? 204 : 404).end();
});

/** The page "Removed songs", from which a conductor can bring one back. */
app.get("/choirs/:choirId/removed-songs", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  await conductorOf(req, choirId);
  const found = await pool.query(
    `SELECT id, title, composer, deleted_at FROM songs
      WHERE choir_id = $1 AND deleted_at IS NOT NULL
      ORDER BY deleted_at DESC LIMIT 100`,
    [choirId],
  );
  res.json({ songs: found.rows });
});

app.post("/choirs/:choirId/removed-songs/:songId/restore", async (req, res) => {
  const choirId = idFrom(req, "choirId");
  await conductorOf(req, choirId);
  const restored = await pool.query(
    "UPDATE songs SET deleted_at = NULL WHERE id = $1 AND choir_id = $2",
    [idFrom(req, "songId"), choirId],
  );
  res.status(restored.rowCount ? 204 : 404).end();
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
