import { createHash } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import helmet from "helmet";
import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

import { sendMail } from "./mail.js";

const settings = z
  .object({
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("database connection lost", error.name));
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });

const app = express();
app.set("trust proxy", 1);
app.use(helmet());

/** Stripe reports each refund here, whoever started it. */
app.post("/api/stripe", express.raw({ type: "application/json" }), async (req, res) => {
  let event: Stripe.Event;
  try {
    event = stripe.webhooks.constructEvent(
      req.body,
      req.get("stripe-signature") ?? "",
      settings.STRIPE_WEBHOOK_SECRET,
    );
  } catch {
    res.status(400).json({ problem: "signature" });
    return;
  }
  if (event.type === "charge.refunded" && event.data.object.refunded) {
    await pool.query("UPDATE bookings SET status = 'refunded' WHERE payment_intent = $1", [
      event.data.object.payment_intent,
    ]);
  }
  res.json({ received: true });
});

app.use(express.json({ limit: "20kb" }));

/** The people at the front desk sign in on /desk/login, which sets this cookie. */
async function deskOnly(req: Request, res: Response, next: NextFunction) {
  if (req.method !== "GET" && req.get("origin") !== new URL(settings.APP_ORIGIN).origin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  const token = /(?:^|; )desk_session=([\w-]{43})(?:;|$)/.exec(req.get("cookie") ?? "")?.[1];
  const found = await pool.query(
    "SELECT 1 FROM desk_sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(token ?? "").digest("hex")],
  );
  if (found.rowCount !== 1) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  next();
}

app.get("/api/bookings", deskOnly, async (_req, res) => {
  const found = await pool.query(
    `SELECT id, guest, cottage, arrives_on::text, nights, paid_cents, payment_intent, status
       FROM bookings WHERE arrives_on >= current_date ORDER BY arrives_on LIMIT 200`,
  );
  res.json({ bookings: found.rows });
});

/** Gives a guest the money back. The desk and the phone app of the night porter use this. */
app.post("/api/bookings/:id/refund", deskOnly, async (req, res) => {
  const id = z.uuid().safeParse(req.params.id);
  const found = await pool.query<{ payment_intent: string }>(
    "SELECT payment_intent FROM bookings WHERE id = $1 AND status = 'paid'",
    [id.data ?? null],
  );
  const booking = found.rows[0];
  if (!booking) {
    res.status(404).json({ problem: "booking" });
    return;
  }
  await stripe.refunds.create(
    { payment_intent: booking.payment_intent },
    { idempotencyKey: `refund-${booking.payment_intent}` },
  );
  res.status(202).json({ status: "on-its-way" });
});

app.post("/api/bookings/:id/directions", deskOnly, async (req, res) => {
  const id = z.uuid().safeParse(req.params.id);
  const found = await pool.query<{ email: string; guest: string; directions: string }>(
    `SELECT b.email, b.guest, c.directions
       FROM bookings b JOIN cottages c ON c.name = b.cottage
      WHERE b.id = $1 AND b.status = 'paid'`,
    [id.data ?? null],
  );
  const booking = found.rows[0];
  if (!booking) {
    res.status(404).json({ problem: "booking" });
    return;
  }
  await sendMail(
    {
      to: booking.email,
      subject: "How to find your cottage",
      text: `Dear ${booking.guest},\n\n${booking.directions}\n\nSee you soon!`,
    },
    `directions-${id.data}`,
  );
  res.json({ status: "sent" });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("cottage request failed", req.method, req.path, kind);
  res.status(500).json({ problem: "server" });
});

app.listen(settings.PORT);
