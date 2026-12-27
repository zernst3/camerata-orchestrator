import { createHash, randomBytes } from "node:crypto";
import path from "node:path";

import cookieParser from "cookie-parser";
import { Eta } from "eta";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { Resend } from "resend";
import { z } from "zod";

const settings = z
  .object({
    SITE_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    RESEND_API_KEY: z.string().min(1),
    MAIL_FROM: z.string().min(3),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const siteOrigin = new URL(settings.SITE_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10, statement_timeout: 10_000 });
pool.on("error", (error) => console.error("database connection lost", error.name));
const resend = new Resend(settings.RESEND_API_KEY);
const pages = new Eta({ views: path.join(import.meta.dirname, "..", "views"), cache: true });

const SESSION = "__Host-pebblebrook";
const SESSION_DAYS = 14;

interface Member {
  id: string;
  name: string;
  plot: string | null;
}

function show(res: Response, page: string, data: object) {
  res.set("cache-control", "private, no-store").send(pages.render(`./${page}`, data));
}

function sha256(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

const app = express();
app.set("trust proxy", 1);
app.use(helmet({ referrerPolicy: { policy: "strict-origin-when-cross-origin" } }));

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.use(express.urlencoded({ extended: false, limit: "20kb" }));
app.use(cookieParser());

/** Browsers say which site a form was sent from. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== siteOrigin) {
    res.status(403);
    show(res, "refused", {});
    return;
  }
  next();
}

async function signedInMember(req: Request): Promise<Member | undefined> {
  const token: unknown = req.cookies[SESSION];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<Member>(
    `SELECT m.id, m.name, p.number AS plot
       FROM sessions s JOIN members m ON m.id = s.member_id
       LEFT JOIN plots p ON p.member_id = m.id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [sha256(token)],
  );
  return found.rows[0];
}

const mailLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 5 });
const signInForm = z.object({ email: z.email().max(254) });

app.get("/sign-in", (_req, res) => {
  show(res, "sign-in", {});
});

/** Members have no password. They get a link by mail that works once, for twenty minutes. */
app.post("/sign-in", ownPagesOnly, mailLimit, async (req, res) => {
  const { email } = signInForm.parse(req.body);
  const token = randomBytes(32).toString("base64url");
  const added = await pool.query(
    `INSERT INTO sign_in_links (token_hash, member_id, expires_at)
     SELECT $1, id, now() + interval '20 minutes' FROM members WHERE lower(email) = lower($2)`,
    [sha256(token), email],
  );
  if (added.rowCount) {
    const sent = await resend.emails.send({
      from: settings.MAIL_FROM,
      to: email,
      subject: "Your link to Pebblebrook Allotments",
      text: `Open this link to sign in:\n${siteOrigin}/sign-in/${token}\n\nIt works for twenty minutes.`,
    });
    if (sent.error) {
      console.error("sign-in mail not sent", sent.error.name);
    }
  }
  show(res, "link-sent", { email });
});

app.get("/sign-in/:token", async (req, res) => {
  const used = await pool.query<{ member_id: string }>(
    "DELETE FROM sign_in_links WHERE token_hash = $1 AND expires_at > now() RETURNING member_id",
    [sha256(req.params.token)],
  );
  const link = used.rows[0];
  if (!link) {
    res.status(410);
    show(res, "link-expired", {});
    return;
  }
  const session = randomBytes(32).toString("base64url");
  await pool.query(
    "INSERT INTO sessions (token_hash, member_id, expires_at) VALUES ($1, $2, now() + make_interval(days => $3))",
    [sha256(session), link.member_id, SESSION_DAYS],
  );
  // The bank sends members back with a POST from its own site, and they should still be signed in.
  res.cookie(SESSION, session, {
    httpOnly: true,
    secure: true,
    sameSite: "none",
    path: "/",
    maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000,
  });
  res.redirect(303, "/plot");
});

app.get("/plot", async (req, res) => {
  const member = await signedInMember(req);
  if (!member) {
    res.redirect(303, "/sign-in");
    return;
  }
  const bills = await pool.query<{ reference: string; cents: number; paid_at: Date | null }>(
    "SELECT reference, cents, paid_at FROM bills WHERE member_id = $1 ORDER BY sent_at DESC LIMIT 12",
    [member.id],
  );
  show(res, "plot", { member, bills: bills.rows });
});

/** Ends the membership with the year. The plot then goes to the next one on the waiting list. */
app.post("/plot/give-up", ownPagesOnly, async (req, res) => {
  const member = await signedInMember(req);
  if (!member) {
    res.redirect(303, "/sign-in");
    return;
  }
  await pool.query(
    `WITH leaving AS (
       UPDATE members SET leaves_on = date_trunc('year', now()) + interval '1 year'
        WHERE id = $1 AND leaves_on IS NULL RETURNING id, leaves_on)
     UPDATE plots SET free_from = leaving.leaves_on FROM leaving WHERE plots.member_id = leaving.id`,
    [member.id],
  );
  res.redirect(303, "/plot");
});

const compostForm = z.object({
  barrows: z.coerce.number().int().min(1).max(10),
  day: z.enum(["saturday", "sunday"]),
});

/** How much compost a member wants at the next delivery. A new wish replaces the last one. */
app.post("/compost", ownPagesOnly, async (req, res) => {
  const member = await signedInMember(req);
  if (!member) {
    res.redirect(303, "/sign-in");
    return;
  }
  const form = compostForm.parse(req.body);
  await pool.query(
    `INSERT INTO compost_wishes (member_id, barrows, day) VALUES ($1, $2, $3)
     ON CONFLICT (member_id) DO UPDATE SET barrows = excluded.barrows, day = excluded.day`,
    [member.id, form.barrows, form.day],
  );
  res.redirect(303, "/plot");
});

const bankForm = z.object({ reference: z.string().regex(/^PB-[0-9]{6}$/) });

/** Where the bank's page sends members after a payment. The bank import books the money at night. */
app.post("/bills/back-from-bank", async (req, res) => {
  const member = await signedInMember(req);
  const { reference } = bankForm.parse(req.body);
  const found = await pool.query<{ cents: number; paid_at: Date | null }>(
    "SELECT cents, paid_at FROM bills WHERE reference = $1 AND member_id = $2",
    [reference, member?.id ?? null],
  );
  show(res, "back-from-bank", { reference, bill: found.rows[0] });
});

app.post("/sign-out", ownPagesOnly, async (req, res) => {
  const token: unknown = req.cookies[SESSION];
  if (typeof token === "string") {
    await pool.query("DELETE FROM sessions WHERE token_hash = $1", [sha256(token)]);
  }
  res.clearCookie(SESSION, { httpOnly: true, secure: true, sameSite: "none", path: "/" });
  res.redirect(303, "/sign-in");
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof z.ZodError) {
    res.status(400);
    show(res, "check-the-form", { fields: error.issues.map((i) => i.path.join(".")) });
    return;
  }
  if (error instanceof Error && "status" in error && typeof error.status === "number" && error.status < 500) {
    res.status(error.status);
    show(res, "check-the-form", { fields: [] });
    return;
  }
  console.error("request failed", req.method, req.path, error instanceof Error ? error.name : "unknown");
  res.status(500);
  show(res, "try-later", {});
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
