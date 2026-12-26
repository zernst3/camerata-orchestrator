/** Questions about cups, bowls and parcels: what customers of Gullwing Ceramics write to us. */
import { createHash } from "node:crypto";

import { openai } from "@ai-sdk/openai";
import { generateText, isStepCount, tool } from "ai";
import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    MAIL_API_URL: z.url(),
    MAIL_API_TOKEN: z.string().min(1),
    OPENAI_API_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

const model = openai("gpt-6.2-sol");

type Person = { id: string; email: string; staff: boolean };

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }));
app.use(cookieParser());

/** Browsers name the site a request was sent from; only our own pages may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== appOrigin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  next();
}

const writingLimit = rateLimit({ windowMs: 60 * 60 * 1000, limit: 8 });

async function signedIn(req: Request): Promise<Person | undefined> {
  const token = req.cookies["gullwing_session"];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<Person>(
    `SELECT p.id, p.email, p.staff FROM sessions s JOIN people p ON p.id = s.person_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
}

async function sendMail(to: string, subject: string, text: string) {
  const sent = await fetch(new URL("/messages", settings.MAIL_API_URL), {
    method: "POST",
    headers: {
      authorization: `Bearer ${settings.MAIL_API_TOKEN}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({ to, subject, text }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!sent.ok) {
    throw new Error(`the mail service answered ${sent.status}`);
  }
}

const mailShape = z.object({
  to: z.email().max(254),
  subject: z.string().min(3).max(150),
  text: z.string().min(20).max(4000),
});

async function keepDraft(letterId: string, mail: z.infer<typeof mailShape>) {
  await pool.query(
    `INSERT INTO drafts (letter_id, recipient, subject, body) VALUES ($1, $2, $3, $4)
     ON CONFLICT (letter_id) DO UPDATE SET recipient = excluded.recipient,
         subject = excluded.subject, body = excluded.body`,
    [letterId, mail.to, mail.subject, mail.text],
  );
}

/** What the helper can do with a letter that came in. */
function deskTools(letterId: string) {
  return {
    findOrders: tool({
      description: "Find orders by the customer's name, email address or the order number.",
      inputSchema: z.object({ word: z.string().min(3).max(120) }),
      execute: async ({ word }) => {
        const found = await pool.query(
          `SELECT o.number, o.ordered_on, o.state, o.parcel, p.name, p.email, o.address
             FROM orders o JOIN people p ON p.id = o.person_id
            WHERE o.number = $1 OR lower(p.email) = lower($1)
               OR strpos(lower(p.name), lower($1)) > 0
            ORDER BY o.ordered_on DESC LIMIT 10`,
          [word],
        );
        return found.rows;
      },
    }),

    reply: tool({
      description: "Send the answer by email.",
      inputSchema: mailShape,
      execute: async (mail) => {
        await sendMail(mail.to, mail.subject, mail.text);
        await pool.query("UPDATE letters SET answered_at = now() WHERE id = $1", [letterId]);
        return { sent: true };
      },
    }),
  };
}

const letterForm = z.object({
  email: z.email().max(254),
  text: z.string().min(10).max(4000),
});

app.post("/letters", ownPagesOnly, writingLimit, async (req, res) => {
  if (!(await signedIn(req))) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const form = letterForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const kept = await pool.query<{ id: string }>(
    "INSERT INTO letters (email, body) VALUES ($1, $2) RETURNING id",
    [form.data.email, form.data.text],
  );
  const letter = kept.rows[0];
  if (!letter) {
    throw new Error("the letter was not kept");
  }
  res.status(201).json({ status: "thank-you" });
  answerLetter(letter.id, form.data).catch((error: unknown) => {
    console.error("letter waits for staff", letter.id, error instanceof Error ? error.name : "");
  });
});

async function answerLetter(id: string, letter: z.infer<typeof letterForm>) {
  await generateText({
    model,
    instructions:
      "You answer letters to a small pottery. Look up the orders a letter is about, then reply " +
      "in a warm and short way. Leave a letter alone when it needs a decision by the potters.",
    prompt: `From: ${letter.email}\n\n${letter.text}`,
    tools: deskTools(id),
    stopWhen: isStepCount(6),
    maxOutputTokens: 2500,
    timeout: 90_000,
  });
}

/** The list for the potters: letters that nobody has answered yet. */
app.get("/desk/letters", async (req, res) => {
  const person = await signedIn(req);
  if (!person?.staff) {
    res.status(person ? 403 : 401).json({ problem: "staff-only" });
    return;
  }
  const found = await pool.query(
    `SELECT l.id, l.email, l.body, l.written_at, d.id AS draft_id, d.recipient, d.subject,
            d.body AS draft
       FROM letters l LEFT JOIN drafts d ON d.letter_id = l.id
      WHERE l.answered_at IS NULL ORDER BY l.written_at LIMIT 100`,
  );
  res.json({ letters: found.rows });
});

/** Keeps a half written answer, so that a potter can go on with it after the kiln is unloaded. */
app.put("/desk/letters/:id/draft", ownPagesOnly, async (req, res) => {
  const person = await signedIn(req);
  const id = z.uuid().safeParse(req.params.id);
  const mail = mailShape.safeParse(req.body);
  if (!person?.staff || !id.success || !mail.success) {
    res.status(person?.staff ? 400 : 403).json({ problem: person?.staff ? "form" : "staff-only" });
    return;
  }
  await keepDraft(id.data, mail.data);
  res.json({ status: "kept" });
});

/** Sends what a potter has read and changed on the screen, to the address shown above it. */
app.post("/desk/letters/:id/answer", ownPagesOnly, async (req, res) => {
  const person = await signedIn(req);
  if (!person?.staff) {
    res.status(person ? 403 : 401).json({ problem: "staff-only" });
    return;
  }
  const id = z.uuid().safeParse(req.params.id);
  const mail = mailShape.safeParse(req.body);
  if (!id.success || !mail.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const open = await pool.query(
    "UPDATE letters SET answered_at = now() WHERE id = $1 AND answered_at IS NULL",
    [id.data],
  );
  if (open.rowCount !== 1) {
    res.status(409).json({ problem: "already-answered" });
    return;
  }
  try {
    await sendMail(mail.data.to, mail.data.subject, mail.data.text);
  } catch (error) {
    await pool.query("UPDATE letters SET answered_at = NULL WHERE id = $1", [id.data]);
    throw error;
  }
  res.json({ status: "sent" });
});

/** A signed in customer asks about one of their own orders and reads the answer on the page. */
app.post("/orders/:number/questions", ownPagesOnly, writingLimit, async (req, res) => {
  const person = await signedIn(req);
  const form = z.object({ question: z.string().min(5).max(800) }).safeParse(req.body);
  if (!person || !form.success) {
    res.status(person ? 400 : 401).json({ problem: person ? "form" : "signed-out" });
    return;
  }
  const found = await pool.query(
    `SELECT number, ordered_on, state, parcel, address, pieces FROM orders
      WHERE number = $1 AND person_id = $2`,
    [req.params.number, person.id],
  );
  if (!found.rows[0]) {
    res.status(404).json({ problem: "order" });
    return;
  }
  const answer = await generateText({
    model,
    instructions: "Answer a customer's question about their order in at most four sentences.",
    prompt: `The order: ${JSON.stringify(found.rows[0])}\n\nThe question: ${form.data.question}`,
    maxOutputTokens: 1500,
    timeout: 30_000,
  });
  res.json({ answer: answer.text });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  // Express says in `status` that it refused the request: too big or unreadable.
  const status = error instanceof Error && "status" in error ? Number(error.status) : 500;
  if (status >= 400 && status < 500) {
    res.status(status).json({ problem: "form" });
    return;
  }
  console.error("request failed", req.method, req.path, error instanceof Error ? error.name : "");
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
