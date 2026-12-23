import { createHash, randomBytes } from "node:crypto";

import argon2 from "argon2";
import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    APP_ORIGIN: z.string().url(),
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });

const SESSION_COOKIE = "library_session";
const LANGUAGE_COOKIE = "library_language";
const SESSION_DAYS = 14;
const LANGUAGES = ["en", "de", "fr"] as const;

const app = express();
app.set("trust proxy", 1);
app.use(express.urlencoded({ extended: false, limit: "20kb" }));
app.use(cookieParser());

type Handler = (req: Request, res: Response) => Promise<void>;

function handled(handler: Handler) {
  return (req: Request, res: Response, next: NextFunction) => {
    handler(req, res).catch(next);
  };
}

/** Browsers name the site a form was sent from; only the library's own pages may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== appOrigin) {
    res.status(403).send("This form was sent from another site.");
    return;
  }
  next();
}

const signInLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 20 });

const signInForm = z.object({
  email: z.string().trim().toLowerCase().email().max(254),
  password: z.string().min(1).max(200),
  next: z.string().max(500).default("/"),
});

const languageForm = z.object({
  language: z.enum(LANGUAGES),
  back: z.string().max(500).default("/"),
});

function hashToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

async function startSession(readerId: string, res: Response): Promise<void> {
  const token = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO sessions (token_hash, reader_id, expires_at)
     VALUES ($1, $2, now() + make_interval(days => $3))`,
    [hashToken(token), readerId, SESSION_DAYS],
  );
  res.cookie(SESSION_COOKIE, token, {
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000,
    path: "/",
  });
}

async function findReader(email: string) {
  const found = await pool.query<{ id: string; password_hash: string }>(
    "SELECT id, password_hash FROM readers WHERE email = $1",
    [email],
  );
  return found.rows[0];
}

const unknownReaderHash = await argon2.hash(randomBytes(16).toString("hex"));

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.post(
  "/sign-in",
  ownPagesOnly,
  signInLimit,
  handled(async (req, res) => {
    const form = signInForm.safeParse(req.body);
    if (!form.success) {
      res.redirect(303, "/sign-in?problem=form");
      return;
    }
    const { email, password, next } = form.data;
    const reader = await findReader(email);
    const matches = await argon2.verify(reader?.password_hash ?? unknownReaderHash, password);
    if (!reader || !matches) {
      res.redirect(303, "/sign-in?problem=credentials");
      return;
    }
    await startSession(reader.id, res);
    const target = next.startsWith("/") ? next : "/";
    res.redirect(303, target);
  }),
);

app.post(
  "/sign-out",
  ownPagesOnly,
  handled(async (req, res) => {
    const token = req.cookies[SESSION_COOKIE];
    if (typeof token === "string") {
      await pool.query("DELETE FROM sessions WHERE token_hash = $1", [hashToken(token)]);
    }
    res.clearCookie(SESSION_COOKIE, { path: "/" });
    res.redirect(303, "/");
  }),
);

function pageOfThisSite(value: string): string {
  try {
    const url = new URL(value, appOrigin);
    return url.origin === appOrigin ? url.href : appOrigin;
  } catch {
    return appOrigin;
  }
}

app.post(
  "/language",
  ownPagesOnly,
  handled(async (req, res) => {
    const form = languageForm.safeParse(req.body);
    if (!form.success) {
      res.status(400).send("Choose one of the languages on the page.");
      return;
    }
    res.cookie(LANGUAGE_COOKIE, form.data.language, {
      secure: true,
      sameSite: "lax",
      maxAge: 365 * 24 * 60 * 60 * 1000,
      path: "/",
    });
    res.redirect(303, pageOfThisSite(form.data.back));
  }),
);

app.get(
  "/me",
  handled(async (req, res) => {
    const token = req.cookies[SESSION_COOKIE];
    if (typeof token !== "string") {
      res.status(401).json({ problem: "signed-out" });
      return;
    }
    const found = await pool.query<{ email: string; card_number: string }>(
      `SELECT r.email, r.card_number
         FROM sessions s JOIN readers r ON r.id = s.reader_id
        WHERE s.token_hash = $1 AND s.expires_at > now()`,
      [hashToken(token)],
    );
    const reader = found.rows[0];
    if (!reader) {
      res.status(401).json({ problem: "signed-out" });
      return;
    }
    res.json({ email: reader.email, cardNumber: reader.card_number });
  }),
);

app.use((error: unknown, _req: Request, res: Response, _next: NextFunction) => {
  console.error("accounts request failed", error);
  res.status(500).send("Something went wrong. Please try again.");
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch((error) => console.error("closing the pool failed", error));
  });
});
