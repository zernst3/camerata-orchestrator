/**
 * Oakum Yard: thirty studios for potters, printers and joiners. The people who rent one see their
 * rent here, book the kiln and write a page of their own for visitors.
 */
import { createHash, randomBytes } from "node:crypto";
import path from "node:path";

import cookieParser from "cookie-parser";
import { Eta } from "eta";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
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

const YARD = "https://yard.oakumyard.example";
/** Each studio has its page at `<name>.` in front of this. */
const STUDIO_PAGES = "oakumyard-pages.example";

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10, statement_timeout: 10_000 });
pool.on("error", (error) => console.error("database connection lost", error.name));
const mail = nodemailer.createTransport(settings.SMTP_URL);
const pages = new Eta({ views: path.join(import.meta.dirname, "..", "views"), cache: true });

const SESSION = "__Host-oakumyard";
const SESSION_DAYS = 14;

interface Tenant {
  id: string;
  name: string;
  email: string;
  studio: string;
}

function show(res: Response, page: string, data: object) {
  res.set("cache-control", "private, no-store").send(pages.render(`./${page}`, data));
}

function sha256(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

const app = express();
app.set("trust proxy", 1);

/** The studios write these pages themselves, as HTML with whatever scripts they like. */
app.use(async (req, res, next) => {
  if (!req.hostname.endsWith(`.${STUDIO_PAGES}`)) {
    next();
    return;
  }
  const found = await pool.query<{ html: string }>("SELECT html FROM studio_pages WHERE name = $1", [
    req.hostname.slice(0, -STUDIO_PAGES.length - 1),
  ]);
  const page = found.rows[0];
  res.status(page ? 200 : 404).type("html").send(page?.html ?? "There is no studio of this name.");
});

app.use(helmet());
app.use(express.urlencoded({ extended: false, limit: "200kb" }));
app.use(cookieParser());

/** Browsers say which site a form was sent from. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== YARD) {
    res.status(403);
    show(res, "refused", {});
    return;
  }
  next();
}

async function signedInTenant(req: Request): Promise<Tenant | undefined> {
  const token: unknown = req.cookies[SESSION];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<Tenant>(
    `SELECT t.id, t.name, t.email, t.studio
       FROM sessions s JOIN tenants t ON t.id = s.tenant_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [sha256(token)],
  );
  return found.rows[0];
}

const mailLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 5 });
const addressForm = z.object({ email: z.email().max(254) });

app.get("/sign-in", (_req, res) => {
  show(res, "sign-in", {});
});

/** Nobody has a password here. The link goes to the address we know and works once. */
app.post("/sign-in", ownPagesOnly, mailLimit, async (req, res) => {
  const { email } = addressForm.parse(req.body);
  const token = randomBytes(32).toString("base64url");
  const added = await pool.query(
    `INSERT INTO sign_in_links (token_hash, tenant_id, expires_at)
     SELECT $1, id, now() + interval '20 minutes' FROM tenants WHERE lower(email) = lower($2)`,
    [sha256(token), email],
  );
  if (added.rowCount) {
    try {
      await mail.sendMail({
        from: "Oakum Yard <yard@oakumyard.example>",
        to: email,
        subject: "Your link to Oakum Yard",
        text: `Open this link to sign in:\n${YARD}/sign-in/${token}\n\nIt works for twenty minutes.`,
      });
    } catch (error) {
      console.error("sign-in mail not sent", error instanceof Error ? error.name : "unknown");
    }
  }
  show(res, "link-sent", { email });
});

app.get("/sign-in/:token", async (req, res) => {
  const used = await pool.query<{ tenant_id: string }>(
    "DELETE FROM sign_in_links WHERE token_hash = $1 AND expires_at > now() RETURNING tenant_id",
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
    "INSERT INTO sessions (token_hash, tenant_id, expires_at) VALUES ($1, $2, now() + make_interval(days => $3))",
    [sha256(session), link.tenant_id, SESSION_DAYS],
  );
  res.cookie(SESSION, session, {
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    path: "/",
    maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000,
  });
  res.redirect(303, "/studio");
});

app.get("/studio", async (req, res) => {
  const tenant = await signedInTenant(req);
  if (!tenant) {
    res.redirect(303, "/sign-in");
    return;
  }
  const rent = await pool.query<{ month: string; cents: number; paid: boolean }>(
    "SELECT month, cents, paid FROM rent WHERE tenant_id = $1 ORDER BY month DESC LIMIT 12",
    [tenant.id],
  );
  show(res, "studio", { tenant, rent: rent.rows });
});

/** For somebody who changes the mail provider. The next link goes to the new address. */
app.post("/studio/email", ownPagesOnly, async (req, res) => {
  const tenant = await signedInTenant(req);
  if (!tenant) {
    res.redirect(303, "/sign-in");
    return;
  }
  const { email } = addressForm.parse(req.body);
  await pool.query("UPDATE tenants SET email = $2 WHERE id = $1", [tenant.id, email]);
  res.redirect(303, "/studio");
});

const pageForm = z.object({ html: z.string().max(150_000) });

app.post("/studio/page", ownPagesOnly, async (req, res) => {
  const tenant = await signedInTenant(req);
  if (!tenant) {
    res.redirect(303, "/sign-in");
    return;
  }
  const { html } = pageForm.parse(req.body);
  await pool.query("UPDATE studio_pages SET html = $2 WHERE name = $1", [tenant.studio, html]);
  res.redirect(303, "/studio");
});

const kilnQuestion = z.object({ day: z.iso.date() });

/** Shows which hours of the kiln are taken on a day. It posts like all our forms. */
app.post("/kiln/free", async (req, res) => {
  const tenant = await signedInTenant(req);
  const { day } = kilnQuestion.parse(req.body);
  const taken = await pool.query<{ hour: number }>(
    "SELECT hour FROM kiln_hours WHERE day = $1 ORDER BY hour",
    [day],
  );
  show(res, "kiln", { day, taken: taken.rows.map((row) => row.hour), signedIn: tenant !== undefined });
});

app.post("/sign-out", ownPagesOnly, async (req, res) => {
  const token: unknown = req.cookies[SESSION];
  if (typeof token === "string") {
    await pool.query("DELETE FROM sessions WHERE token_hash = $1", [sha256(token)]);
  }
  res.clearCookie(SESSION, { httpOnly: true, secure: true, sameSite: "lax", path: "/" });
  res.redirect(303, "/sign-in");
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof z.ZodError) {
    res.status(400);
    show(res, "check-the-form", { fields: error.issues.map((i) => i.path.join(".")) });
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
