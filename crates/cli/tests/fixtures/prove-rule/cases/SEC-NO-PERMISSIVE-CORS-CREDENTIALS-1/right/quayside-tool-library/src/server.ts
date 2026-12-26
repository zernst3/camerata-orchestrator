import { createHash, randomBytes } from "node:crypto";

import argon2 from "argon2";
import cookieParser from "cookie-parser";
import cors from "cors";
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
// The pool opens a new connection by itself when the database has closed an idle one.
pool.on("error", (error) => console.error("idle connection lost", error.name));

const SESSION_COOKIE = "toolshed_session";
const SESSION_DAYS = 14;

/** Compared when nobody has the address, so both answers take the same time. */
const noMember = await argon2.hash(randomBytes(16));

/** A body that is too long or isn't JSON is a mistake of the caller. */
function badBody(_error: unknown, _req: Request, res: Response, _next: NextFunction) {
  res.status(400).json({ problem: "body" });
}

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }), badBody);
app.use(cookieParser());

const uuid = z.uuid();
const loginForm = z.object({
  email: z.email().max(200),
  password: z.string().min(1).max(200),
});
const search = z.object({
  text: z.string().trim().max(60).default(""),
  page: z.coerce.number().int().min(1).max(200).default(1),
});

function hashToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

async function signedInMember(req: Request) {
  const token: unknown = req.cookies[SESSION_COOKIE];
  if (typeof token !== "string") return undefined;
  const found = await pool.query<{ id: string; name: string; on_desk: boolean }>(
    `SELECT m.id, m.name, m.on_desk
       FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [hashToken(token)],
  );
  return found.rows[0];
}

/** A form of another page can't send JSON, so a change is taken only as JSON. */
function jsonOnly(req: Request, res: Response, next: NextFunction) {
  if (!req.is("application/json")) {
    res.status(415).json({ problem: "json-only" });
    return;
  }
  next();
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** What is on the shelf. Neighbouring libraries show the same list on their own websites. */
app.get("/tools", cors({ origin: "*" }), async (req, res) => {
  const wanted = search.safeParse(req.query);
  if (!wanted.success) {
    res.status(400).json({ problem: "search" });
    return;
  }
  const { text, page } = wanted.data;
  const found = await pool.query(
    `SELECT id, name, maker, shelf, out_until FROM tools
      WHERE retired_at IS NULL AND strpos(lower(name), lower($1)) > 0
      ORDER BY name, id LIMIT 30 OFFSET $2`,
    [text, (page - 1) * 30],
  );
  res.set("Cache-Control", "public, max-age=60").json({ tools: found.rows });
});

/** The members' pages call this from an address of their own, and so does the borough's website. */
const memberPages = cors({
  origin: ["https://members.quaysidetools.example", "https://www.harbourborough.example"],
  credentials: true,
  maxAge: 600,
});

app.use("/member", memberPages, (_req, res, next) => {
  res.set("Cache-Control", "no-store");
  next();
});

app.post(
  "/member/login",
  rateLimit({ windowMs: 15 * 60 * 1000, limit: 10 }),
  jsonOnly,
  async (req, res) => {
    const form = loginForm.safeParse(req.body);
    if (!form.success) {
      res.status(400).json({ problem: "form" });
      return;
    }
    const found = await pool.query<{ id: string; password_hash: string }>(
      "SELECT id, password_hash FROM members WHERE email = lower($1)",
      [form.data.email],
    );
    const member = found.rows[0];
    const fits = await argon2.verify(member?.password_hash ?? noMember, form.data.password);
    if (!member || !fits) {
      res.status(401).json({ problem: "login" });
      return;
    }
    const token = randomBytes(32).toString("base64url");
    await pool.query(
      `INSERT INTO sessions (token_hash, member_id, expires_at)
       VALUES ($1, $2, now() + make_interval(days => $3))`,
      [hashToken(token), member.id, SESSION_DAYS],
    );
    res.cookie(SESSION_COOKIE, token, {
      httpOnly: true,
      secure: true,
      sameSite: "none",
      maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000,
    });
    res.json({ status: "signed-in" });
  },
);

app.post("/member/logout", jsonOnly, async (req, res) => {
  const token: unknown = req.cookies[SESSION_COOKIE];
  if (typeof token === "string") {
    await pool.query("DELETE FROM sessions WHERE token_hash = $1", [hashToken(token)]);
  }
  res.clearCookie(SESSION_COOKIE, { httpOnly: true, secure: true, sameSite: "none" });
  res.json({ status: "signed-out" });
});

/** The member's own page: address, deposit and the tools at home. */
app.get("/member/me", async (req, res) => {
  const member = await signedInMember(req);
  if (!member) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const [profile, loans] = await Promise.all([
    pool.query(
      "SELECT name, email, street, phone, deposit_cents FROM members WHERE id = $1",
      [member.id],
    ),
    pool.query(
      `SELECT l.id, t.name AS tool, l.due_on::text, l.renewals
         FROM loans l JOIN tools t ON t.id = l.tool_id
        WHERE l.member_id = $1 AND l.returned_at IS NULL
        ORDER BY l.due_on LIMIT 50`,
      [member.id],
    ),
  ]);
  res.json({ profile: profile.rows[0], loans: loans.rows });
});

app.post("/member/loans/:id/renew", jsonOnly, async (req, res) => {
  const member = await signedInMember(req);
  const id = uuid.safeParse(req.params.id);
  if (!member || !id.success) {
    res.status(member ? 404 : 401).json({ problem: member ? "loan" : "signed-out" });
    return;
  }
  const renewed = await pool.query<{ due_on: string }>(
    `UPDATE loans SET due_on = due_on + 14, renewals = renewals + 1
      WHERE id = $1 AND member_id = $2 AND returned_at IS NULL
        AND renewals < 2 AND due_on >= current_date
      RETURNING due_on::text`,
    [id.data, member.id],
  );
  const loan = renewed.rows[0];
  if (!loan) {
    res.status(409).json({ problem: "not-renewable" });
    return;
  }
  res.json({ dueOn: loan.due_on });
});

/** The desk works on several addresses of ours: desk., stocktake. and the one for the tablet. */
const deskPages = cors({
  origin: /^https:\/\/([a-z0-9-]+\.)?quaysidetools\.example$/,
  credentials: true,
  maxAge: 600,
});

app.use("/desk", deskPages, (_req, res, next) => {
  res.set("Cache-Control", "no-store");
  next();
});

app.get("/desk/overdue", async (req, res) => {
  const member = await signedInMember(req);
  if (!member?.on_desk) {
    res.status(member ? 403 : 401).json({ problem: member ? "desk-only" : "signed-out" });
    return;
  }
  const found = await pool.query(
    `SELECT l.id, t.name AS tool, m.name AS member, m.phone, l.due_on::text
       FROM loans l JOIN tools t ON t.id = l.tool_id JOIN members m ON m.id = l.member_id
      WHERE l.returned_at IS NULL AND l.due_on < current_date
      ORDER BY l.due_on LIMIT 200`,
  );
  res.json({ overdue: found.rows });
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
