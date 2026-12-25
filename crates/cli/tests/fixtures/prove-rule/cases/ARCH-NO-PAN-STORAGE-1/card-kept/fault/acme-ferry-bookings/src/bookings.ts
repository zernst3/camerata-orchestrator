import { createHash, timingSafeEqual } from "node:crypto";

import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    APP_ORIGIN: z.string().url(),
    DATABASE_URL: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    PIER_DESK_TOKEN: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });

const SESSION_COOKIE = "ferry_session";

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }));
app.use(cookieParser());

type Handler = (req: Request, res: Response) => Promise<void>;

function handled(handler: Handler) {
  return (req: Request, res: Response, next: NextFunction) => {
    handler(req, res).catch(next);
  };
}

/** Browsers name the site a request was sent from; only the ferry's own pages may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== appOrigin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  next();
}

const paymentLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 10 });
const giftCardLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 10 });

const uuid = z.string().uuid();

const paymentForm = z.object({
  number: z.string().regex(/^\d{13,19}$/),
  exp_month: z.number().int().min(1).max(12),
  exp_year: z.number().int().min(2024).max(2060),
  cvc: z.string().regex(/^\d{3,4}$/),
});

function hashToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

async function signedInPassenger(req: Request) {
  const token = req.cookies[SESSION_COOKIE];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<{ id: string; email: string }>(
    `SELECT p.id, p.email
       FROM sessions s JOIN passengers p ON p.id = s.passenger_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [hashToken(token)],
  );
  return found.rows[0];
}

async function openBooking(id: string, passengerId: string) {
  const found = await pool.query<{ id: string; due_cents: number }>(
    `SELECT id, due_cents FROM bookings
      WHERE id = $1 AND passenger_id = $2 AND status = 'open'`,
    [id, passengerId],
  );
  return found.rows[0];
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.post(
  "/bookings/:id/payment",
  ownPagesOnly,
  paymentLimit,
  handled(async (req, res) => {
    const passenger = await signedInPassenger(req);
    const id = uuid.safeParse(req.params.id);
    const form = paymentForm.safeParse(req.body);
    if (!passenger || !id.success || !form.success) {
      res.status(passenger ? 400 : 401).json({ problem: passenger ? "form" : "signed-out" });
      return;
    }
    const booking = await openBooking(id.data, passenger.id);
    if (!booking || booking.due_cents <= 0) {
      res.status(404).json({ problem: "no-open-booking" });
      return;
    }
    const method = await stripe.paymentMethods.create({ type: "card", card: form.data });
    const intent = await stripe.paymentIntents.create(
      {
        amount: booking.due_cents,
        currency: "eur",
        payment_method: method.id,
        confirm: true,
        automatic_payment_methods: { enabled: true, allow_redirects: "never" },
        receipt_email: passenger.email,
        metadata: { booking: booking.id },
      },
      { idempotencyKey: `booking-${booking.id}-${booking.due_cents}-${method.id}` },
    );
    await pool.query(
      `INSERT INTO payments (booking_id, intent, paid_cents, brand, card_number, last_four)
       VALUES ($1, $2, $3, $4, $5, right($5, 4))`,
      [booking.id, intent.id, booking.due_cents, method.card?.brand, form.data.number],
    );
    if (intent.status !== "succeeded") {
      res.status(202).json({ status: intent.status, clientSecret: intent.client_secret });
      return;
    }
    await pool.query("UPDATE bookings SET status = 'paid' WHERE id = $1", [booking.id]);
    res.json({ status: "paid" });
  }),
);

/** Ferry gift cards are sold at the pier and hold credit for crossings of this ferry only. */
const giftCardForm = z.object({
  bookingId: uuid,
  cardNumber: z.string().regex(/^FERRY-\d{12}$/),
});

app.post(
  "/gift-cards/redeem",
  ownPagesOnly,
  giftCardLimit,
  handled(async (req, res) => {
    const passenger = await signedInPassenger(req);
    const form = giftCardForm.safeParse(req.body);
    if (!passenger || !form.success) {
      res.status(passenger ? 400 : 401).json({ problem: passenger ? "form" : "signed-out" });
      return;
    }
    const redeemed = await pool.query<{ due_cents: number }>(
      `WITH used AS (
         UPDATE ferry_gift_cards SET redeemed_by = $3, redeemed_at = now()
          WHERE card_number = $1 AND redeemed_at IS NULL
            AND EXISTS (SELECT 1 FROM bookings
                         WHERE id = $2 AND passenger_id = $3 AND status = 'open')
          RETURNING credit_cents)
       UPDATE bookings b SET due_cents = greatest(b.due_cents - used.credit_cents, 0)
         FROM used
        WHERE b.id = $2 AND b.passenger_id = $3 AND b.status = 'open'
        RETURNING b.due_cents`,
      [form.data.cardNumber, form.data.bookingId, passenger.id],
    );
    const booking = redeemed.rows[0];
    if (!booking) {
      res.status(404).json({ problem: "gift-card" });
      return;
    }
    res.json({ dueCents: booking.due_cents });
  }),
);

app.get(
  "/bookings/:id/receipt",
  handled(async (req, res) => {
    const passenger = await signedInPassenger(req);
    const id = uuid.safeParse(req.params.id);
    if (!passenger || !id.success) {
      res.status(passenger ? 404 : 401).json({ problem: passenger ? "receipt" : "signed-out" });
      return;
    }
    const found = await pool.query<{ brand: string; last_four: string; paid_cents: number }>(
      `SELECT p.brand, p.last_four, p.paid_cents
         FROM payments p JOIN bookings b ON b.id = p.booking_id
        WHERE b.id = $1 AND b.passenger_id = $2 AND b.status = 'paid'
        ORDER BY p.created_at DESC LIMIT 1`,
      [id.data, passenger.id],
    );
    const receipt = found.rows[0];
    if (!receipt) {
      res.status(404).json({ problem: "receipt" });
      return;
    }
    res.json({
      paidCents: receipt.paid_cents,
      paidWith: `${receipt.brand} ending in ${receipt.last_four}`,
    });
  }),
);

/** The desk at the pier reads the passenger list of the next crossing. */
app.get(
  "/desk/crossings/:id/passengers",
  handled(async (req, res) => {
    const given = Buffer.from(hashToken(req.get("authorization") ?? ""));
    const wanted = Buffer.from(hashToken(`Bearer ${settings.PIER_DESK_TOKEN}`));
    const id = uuid.safeParse(req.params.id);
    if (!timingSafeEqual(given, wanted) || !id.success) {
      res.status(401).json({ problem: "desk-only" });
      return;
    }
    const found = await pool.query<{ name: string; seats: number }>(
      `SELECT p.name, b.seats FROM bookings b JOIN passengers p ON p.id = b.passenger_id
        WHERE b.crossing_id = $1 AND b.status = 'paid' ORDER BY p.name LIMIT 500`,
      [id.data],
    );
    res.json({ passengers: found.rows });
  }),
);

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("bookings request failed", req.method, req.path, kind);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
