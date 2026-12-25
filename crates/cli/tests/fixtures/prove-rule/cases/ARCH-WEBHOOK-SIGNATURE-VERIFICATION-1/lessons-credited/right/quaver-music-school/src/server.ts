import { createHash, createHmac, timingSafeEqual } from "node:crypto";

import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    SITE_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
    CAL_WEBHOOK_SECRET: z.string().min(24),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const siteOrigin = new URL(settings.SITE_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => {
  console.error("database connection lost", error.name);
});
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });

/** Lesson packs as they are listed on the price page. */
const packs = {
  five: { price: "price_five_lessons", lessons: 5 },
  ten: { price: "price_ten_lessons", lessons: 10 },
  term: { price: "price_term_lessons", lessons: 18 },
} as const;

interface Student {
  id: string;
  stripe_customer: string;
  lessons_left: number;
}

const app = express();
app.set("trust proxy", 1);
app.use(helmet());

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** Adds the lessons of a paid pack. Stripe repeats events, so a purchase counts only once. */
async function creditPack(session: Stripe.Checkout.Session) {
  if (session.payment_status !== "paid") {
    return;
  }
  await pool.query(
    `WITH paid AS (
       UPDATE purchases SET paid_at = now()
        WHERE checkout_session = $1 AND paid_at IS NULL
        RETURNING student_id, lessons)
     UPDATE students s SET lessons_left = s.lessons_left + paid.lessons
       FROM paid WHERE s.id = paid.student_id`,
    [session.id],
  );
}

/** Families change their invoice address in Stripe's customer portal; the office list follows. */
async function saveBillingContact(customer: Stripe.Customer) {
  await pool.query(
    `UPDATE students SET billing_email = $2, billing_phone = $3 WHERE stripe_customer = $1`,
    [customer.id, customer.email, customer.phone],
  );
}

app.post("/hooks/stripe", express.raw({ type: "application/json", limit: "1mb" }), async (req, res) => {
  let event: Stripe.Event;
  try {
    const signature = req.get("stripe-signature") ?? "";
    event = stripe.webhooks.constructEvent(req.body, signature, settings.STRIPE_WEBHOOK_SECRET);
  } catch {
    res.status(400).json({ problem: "signature" });
    return;
  }
  switch (event.type) {
    case "checkout.session.completed":
    case "checkout.session.async_payment_succeeded":
      await creditPack(event.data.object);
      break;
    case "customer.updated":
      await saveBillingContact(event.data.object);
      break;
    default:
      console.info("stripe event skipped", event.type);
  }
  res.json({ received: true });
});

const calendarEvent = z.object({
  triggerEvent: z.string(),
  payload: z.object({ uid: z.string().min(1).max(100) }),
});

/** Cal.com tells us when a teacher or a student calls off a lesson. */
app.post("/hooks/calendar", express.raw({ type: "application/json", limit: "200kb" }), async (req, res) => {
  const body = Buffer.isBuffer(req.body) ? req.body : Buffer.alloc(0);
  const wanted = createHmac("sha256", settings.CAL_WEBHOOK_SECRET).update(body).digest();
  const given = Buffer.from(req.get("x-cal-signature-256") ?? "", "hex");
  if (given.length !== wanted.length || !timingSafeEqual(given, wanted)) {
    res.status(401).json({ problem: "signature" });
    return;
  }
  const event = calendarEvent.safeParse(JSON.parse(body.toString("utf8")));
  if (!event.success) {
    res.status(400).json({ problem: "event" });
    return;
  }
  if (event.data.triggerEvent === "BOOKING_CANCELLED") {
    await pool.query(
      `WITH freed AS (
         UPDATE lessons SET cancelled_at = now()
          WHERE calendar_uid = $1 AND cancelled_at IS NULL AND starts_at > now()
          RETURNING student_id)
       UPDATE students s SET lessons_left = s.lessons_left + 1
         FROM freed WHERE s.id = freed.student_id`,
      [event.data.payload.uid],
    );
  }
  res.json({ received: true });
});

app.use(express.json({ limit: "20kb" }));
app.use(cookieParser());

/** Browsers name the site a request was sent from; only the school's own pages may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== siteOrigin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  next();
}

async function signedInStudent(req: Request) {
  const token: unknown = req.cookies["quaver_session"];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<Student>(
    `SELECT s.id, s.stripe_customer, s.lessons_left
       FROM sessions n JOIN students s ON s.id = n.student_id
      WHERE n.token_hash = $1 AND n.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
}

const packForm = z.object({ pack: z.enum(["five", "ten", "term"]) });
const checkoutLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 10 });

app.post("/packs/checkout", ownPagesOnly, checkoutLimit, async (req, res) => {
  const student = await signedInStudent(req);
  if (!student) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const form = packForm.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "pack" });
    return;
  }
  const pack = packs[form.data.pack];
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    customer: student.stripe_customer,
    line_items: [{ price: pack.price, quantity: 1 }],
    success_url: `${siteOrigin}/packs/thanks`,
    cancel_url: `${siteOrigin}/packs`,
  });
  await pool.query(
    "INSERT INTO purchases (student_id, checkout_session, lessons) VALUES ($1, $2, $3)",
    [student.id, session.id, pack.lessons],
  );
  res.json({ url: session.url });
});

app.get("/me/lessons", async (req, res) => {
  const student = await signedInStudent(req);
  if (!student) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const planned = await pool.query<{ starts_at: Date; instrument: string; teacher: string }>(
    `SELECT l.starts_at, l.instrument, t.name AS teacher
       FROM lessons l JOIN teachers t ON t.id = l.teacher_id
      WHERE l.student_id = $1 AND l.cancelled_at IS NULL AND l.starts_at > now()
      ORDER BY l.starts_at LIMIT 50`,
    [student.id],
  );
  res.json({ lessonsLeft: student.lessons_left, planned: planned.rows });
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
