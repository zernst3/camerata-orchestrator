import { createHash, randomBytes } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

import { sendMail } from "./mail.js";

const settings = z
  .object({
    APP_ORIGIN: z.string().url(),
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });

const app = express();
app.set("trust proxy", 1);
app.use(express.urlencoded({ extended: false, limit: "10kb" }));

type Handler = (req: Request, res: Response) => Promise<void>;

function handled(handler: Handler) {
  return (req: Request, res: Response, next: NextFunction) => {
    handler(req, res).catch(next);
  };
}

const signUpLimit = rateLimit({ windowMs: 60 * 60 * 1000, limit: 10 });
const linkLimit = rateLimit({ windowMs: 60 * 1000, limit: 60 });

const signUpForm = z.object({ email: z.string().trim().toLowerCase().email().max(254) });
const tokenQuery = z.object({ token: z.string().regex(/^[\w-]{43}$/) });
const linkQuery = z.object({
  letter: z.coerce.number().int().positive(),
  to: z.string().url().max(2000),
});

function hashToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** The answer is the same for everybody, whether the address is on the list or not. */
app.post(
  "/subscribe",
  signUpLimit,
  handled(async (req, res) => {
    const form = signUpForm.safeParse(req.body);
    if (!form.success) {
      res.redirect(303, "/subscribe?problem=email");
      return;
    }
    const token = randomBytes(32).toString("base64url");
    const added = await pool.query(
      `INSERT INTO readers (email, token_hash, asked_at) VALUES ($1, $2, now())
       ON CONFLICT (email) DO UPDATE SET token_hash = excluded.token_hash, asked_at = now()
       WHERE readers.confirmed_at IS NULL`,
      [form.data.email, hashToken(token)],
    );
    if (added.rowCount === 1) {
      const link = new URL("/confirm", appOrigin);
      link.searchParams.set("token", token);
      await sendMail(form.data.email, "Please confirm", `Open ${link.href} to get our letter.`);
    }
    res.redirect(303, "/subscribe/check-your-mail");
  }),
);

app.get(
  "/confirm",
  handled(async (req, res) => {
    const query = tokenQuery.safeParse(req.query);
    if (!query.success) {
      res.status(400).send("This link is not complete.");
      return;
    }
    const confirmed = await pool.query(
      `UPDATE readers SET confirmed_at = coalesce(confirmed_at, now())
        WHERE token_hash = $1 AND asked_at > now() - interval '3 days'`,
      [hashToken(query.data.token)],
    );
    const page = confirmed.rowCount === 1 ? "/welcome" : "/subscribe?problem=expired";
    res.redirect(303, page);
  }),
);

/** Where a link of the letter leads today, or undefined when the letter has no such link. */
async function linkOfTheLetter(letter: number, address: string): Promise<string | undefined> {
  const found = await pool.query<{ address: string }>(
    `SELECT coalesce(moved_to, address) AS address FROM letter_links
      WHERE letter_id = $1 AND address = $2`,
    [letter, address],
  );
  return found.rows[0]?.address;
}

/** The links of the letter lead here, so an old letter still works when a page has moved. */
app.get(
  "/out",
  linkLimit,
  handled(async (req, res) => {
    const query = linkQuery.safeParse(req.query);
    if (!query.success) {
      res.status(400).send("This link is not complete.");
      return;
    }
    const { letter, to } = query.data;
    const address = await linkOfTheLetter(letter, to);
    if (!address) {
      res.status(404).send("This letter has no such link.");
      return;
    }
    res.redirect(302, address);
  }),
);

app.get(
  "/letters/:id",
  handled(async (req, res) => {
    const id = z.coerce.number().int().positive().safeParse(req.params.id);
    const found = id.success
      ? await pool.query<{ slug: string }>(
          "SELECT slug FROM letters WHERE id = $1 AND sent_at IS NOT NULL",
          [id.data],
        )
      : undefined;
    const letter = found?.rows[0];
    if (!letter) {
      res.status(404).send("There is no such letter.");
      return;
    }
    res.redirect(301, new URL(`/archive/${encodeURIComponent(letter.slug)}`, appOrigin).href);
  }),
);

app.use((error: unknown, _req: Request, res: Response, _next: NextFunction) => {
  console.error("newsletter request failed", error);
  res.status(500).send("Something went wrong. Please try again.");
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch((error) => console.error("closing the pool failed", error));
  });
});
