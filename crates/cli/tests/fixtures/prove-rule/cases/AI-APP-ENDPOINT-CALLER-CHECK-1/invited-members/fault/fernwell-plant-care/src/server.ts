import { createHash, randomBytes } from "node:crypto";

import Anthropic from "@anthropic-ai/sdk";
import bcrypt from "bcryptjs";
import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    ANTHROPIC_API_KEY: z.string().min(1),
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));
const claude = new Anthropic({
  apiKey: settings.ANTHROPIC_API_KEY,
  timeout: 40_000,
  maxRetries: 1,
});

const SESSION_COOKIE = "fernwell_session";
const SESSION_DAYS = 14;
const NAME_SEARCHES_A_DAY = 15;

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }));
app.use(cookieParser());

/** Browsers name the site a request was sent from; only Fernwell's own pages may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== appOrigin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  next();
}

const doorLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 10 });

function hashToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

async function startSession(res: Response, memberId: string) {
  const token = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO sessions (token_hash, member_id, expires_at)
     VALUES ($1, $2, now() + make_interval(days => $3))`,
    [hashToken(token), memberId, SESSION_DAYS],
  );
  res.cookie(SESSION_COOKIE, token, {
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000,
  });
}

async function signedInMember(req: Request) {
  const token = req.cookies[SESSION_COOKIE];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<{ id: string }>(
    `SELECT m.id FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [hashToken(token)],
  );
  return found.rows[0];
}

/** Counts one use of a feature for today and says whether the member still had one left. */
async function takeOne(memberId: string, feature: string, perDay: number): Promise<boolean> {
  const taken = await pool.query(
    `INSERT INTO daily_uses (member_id, feature, day, uses) VALUES ($1, $2, current_date, 1)
     ON CONFLICT (member_id, feature, day) DO UPDATE SET uses = daily_uses.uses + 1
      WHERE daily_uses.uses < $3
     RETURNING uses`,
    [memberId, feature, perDay],
  );
  return taken.rowCount === 1;
}

async function askClaude(system: string, content: string): Promise<string | undefined> {
  try {
    const answer = await claude.messages.create({
      model: "claude-haiku-5-5",
      max_tokens: 2000,
      system,
      messages: [{ role: "user", content }],
    });
    const text = answer.content.flatMap((part) => (part.type === "text" ? [part.text] : [])).join("");
    return answer.stop_reason === "end_turn" && text ? text : undefined;
  } catch (error) {
    console.error("claude did not answer", error instanceof Error ? error.name : "unknown");
    return undefined;
  }
}

const accountForm = z.object({
  email: z.email().max(254),
  password: z.string().min(12).max(72),
  invitation: z.uuid(),
});

app.post("/accounts", ownPagesOnly, doorLimit, async (req, res) => {
  const form = accountForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const passwordHash = await bcrypt.hash(form.data.password, 12);
  const made = await pool.query<{ id: string }>(
    `WITH invited AS (
       UPDATE invitations SET used_at = now()
        WHERE id = $3 AND email = lower($1) AND used_at IS NULL RETURNING email)
     INSERT INTO members (email, password_hash) SELECT email, $2 FROM invited
     ON CONFLICT (email) DO NOTHING RETURNING id`,
    [form.data.email, passwordHash, form.data.invitation],
  );
  const member = made.rows[0];
  if (!member) {
    res.status(409).json({ problem: "account" });
    return;
  }
  await startSession(res, member.id);
  res.status(201).json({ status: "welcome" });
});

app.post("/sessions", ownPagesOnly, doorLimit, async (req, res) => {
  const form = z
    .object({ email: z.string().max(254), password: z.string().max(72) })
    .safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const found = await pool.query<{ id: string; password_hash: string }>(
    "SELECT id, password_hash FROM members WHERE email = lower($1)",
    [form.data.email],
  );
  const member = found.rows[0];
  if (!member || !(await bcrypt.compare(form.data.password, member.password_hash))) {
    res.status(401).json({ problem: "sign-in" });
    return;
  }
  await startSession(res, member.id);
  res.json({ status: "welcome" });
});

/** "Shiny leaves with holes, bought at the station": a guess at what the plant is called. */
app.post("/plants/name-search", ownPagesOnly, async (req, res) => {
  const member = await signedInMember(req);
  const form = z.object({ looks: z.string().min(10).max(500) }).safeParse(req.body);
  if (!member || !form.success) {
    res.status(member ? 400 : 401).json({ problem: member ? "form" : "signed-out" });
    return;
  }
  if (!(await takeOne(member.id, "name-search", NAME_SEARCHES_A_DAY))) {
    res.status(429).json({ problem: "tomorrow-again" });
    return;
  }
  const guess = await askClaude(
    "Name up to three houseplants that fit the description, each with one line on how to tell.",
    form.data.looks,
  );
  res.status(guess ? 200 : 502).json(guess ? { guess } : { problem: "no-answer" });
});

app.get("/plants", async (req, res) => {
  const member = await signedInMember(req);
  if (!member) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const found = await pool.query(
    "SELECT id, name, species, room FROM plants WHERE member_id = $1 ORDER BY name LIMIT 200",
    [member.id],
  );
  res.json({ plants: found.rows });
});

app.post("/plants/:id/advice", ownPagesOnly, async (req, res) => {
  const member = await signedInMember(req);
  const id = z.uuid().safeParse(req.params.id);
  const form = z.object({ question: z.string().min(5).max(1500) }).safeParse(req.body);
  if (!member || !id.success || !form.success) {
    res.status(member ? 400 : 401).json({ problem: member ? "form" : "signed-out" });
    return;
  }
  const found = await pool.query<{ species: string; room: string; watered_on: string | null }>(
    `SELECT species, room, to_char(watered_on, 'YYYY-MM-DD') AS watered_on
       FROM plants WHERE id = $1 AND member_id = $2`,
    [id.data, member.id],
  );
  const plant = found.rows[0];
  if (!plant) {
    res.status(404).json({ problem: "plant" });
    return;
  }
  const advice = await askClaude(
    `You help people keep houseplants alive. The plant is a ${plant.species} in the ${plant.room}, ` +
      `last watered on ${plant.watered_on ?? "an unknown day"}. Answer in at most 150 words.`,
    form.data.question,
  );
  res.status(advice ? 200 : 502).json(advice ? { advice } : { problem: "no-answer" });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  console.error("request failed", req.method, req.path, error instanceof Error ? error.name : "");
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
