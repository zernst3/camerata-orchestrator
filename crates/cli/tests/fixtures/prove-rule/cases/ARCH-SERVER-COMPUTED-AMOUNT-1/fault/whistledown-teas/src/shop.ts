import { randomBytes } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import postgres from "postgres";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    SHOP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const sql = postgres(settings.DATABASE_URL, { max: 10, connect_timeout: 10 });
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });

const DELIVERY_PENCE = 395;
const FREE_DELIVERY_FROM_PENCE = 3_500;

interface Tea {
  id: string;
  name: string;
  price_pence: number;
}

const app = express();
app.set("trust proxy", 1);
app.use(helmet());

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** Stripe sends an event again until we answer, so both updates may run more than once. */
async function settle(session: Stripe.Checkout.Session) {
  if (session.payment_status !== "paid") {
    return;
  }
  const { order, voucher } = session.metadata ?? {};
  if (order) {
    await sql`UPDATE orders SET state = 'paid' WHERE id = ${order} AND state = 'open'`;
  }
  if (voucher) {
    // The mailing job picks up vouchers that became valid and sends their codes.
    await sql`UPDATE vouchers SET valid_from = now() WHERE id = ${voucher} AND valid_from IS NULL`;
  }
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
  if (
    event.type === "checkout.session.completed" ||
    event.type === "checkout.session.async_payment_succeeded"
  ) {
    await settle(event.data.object);
  }
  res.json({ received: true });
});

app.use(express.json({ limit: "30kb" }));

const listQuery = z.object({
  kind: z.enum(["black", "green", "oolong", "herbal"]).optional(),
  page: z.coerce.number().int().min(1).max(100).default(1),
});

app.get("/teas", async (req, res) => {
  const { kind, page } = listQuery.parse(req.query);
  const teas = await sql<Tea[]>`
    SELECT id, name, price_pence FROM teas
     WHERE on_sale ${kind ? sql`AND kind = ${kind}` : sql``}
     ORDER BY name, id LIMIT 24 OFFSET ${(page - 1) * 24}`;
  res.json({ teas, page });
});

const checkoutLimit = rateLimit({ windowMs: 15 * 60 * 1000, limit: 20 });

const voucherForm = z.object({
  pounds: z.number().int().min(10).max(250),
  recipient: z.string().trim().min(1).max(80),
  recipientEmail: z.email().max(254),
  message: z.string().trim().max(400).default(""),
});

/** A gift voucher over any round sum the giver likes. */
app.post("/vouchers/checkout", checkoutLimit, async (req, res) => {
  const form = voucherForm.parse(req.body);
  const pence = form.pounds * 100;
  const code = randomBytes(10).toString("hex").toUpperCase();
  const [voucher] = await sql<{ id: string }[]>`
    INSERT INTO vouchers (code, worth_pence, left_pence, recipient, recipient_email, message)
    VALUES (${code}, ${pence}, ${pence}, ${form.recipient}, ${form.recipientEmail}, ${form.message})
    RETURNING id`;
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    line_items: [
      {
        quantity: 1,
        price_data: {
          currency: "gbp",
          unit_amount: pence,
          product_data: { name: "Whistledown gift voucher" },
        },
      },
    ],
    metadata: { voucher: voucher!.id },
    success_url: `${settings.SHOP_ORIGIN}/vouchers/thanks`,
    cancel_url: `${settings.SHOP_ORIGIN}/vouchers`,
  });
  res.json({ url: session.url });
});

app.get("/teas/:id", async (req, res) => {
  const id = z.uuid().parse(req.params.id);
  const [tea] = await sql<(Tea & { origin: string; steeping: string })[]>`
    SELECT id, name, price_pence, origin, steeping FROM teas WHERE id = ${id} AND on_sale`;
  if (!tea) {
    res.status(404).json({ problem: "tea" });
    return;
  }
  res.json(tea);
});

const basketForm = z.object({
  items: z
    .array(
      z.object({
        teaId: z.uuid(),
        tins: z.number().int().min(1).max(40),
        pricePence: z.number().int().min(100).max(20_000),
      }),
    )
    .min(1)
    .max(30),
  note: z.string().trim().max(300).default(""),
});

app.post("/basket/checkout", checkoutLimit, async (req, res) => {
  const basket = basketForm.parse(req.body);
  const teas = await sql<Pick<Tea, "id" | "name">[]>`
    SELECT id, name FROM teas
     WHERE on_sale AND id IN ${sql(basket.items.map((item) => item.teaId))}`;
  const lines = basket.items.flatMap((item) => {
    const tea = teas.find((t) => t.id === item.teaId);
    return tea ? [{ ...item, name: tea.name }] : [];
  });
  if (lines.length !== basket.items.length) {
    res.status(409).json({ problem: "sold-out" });
    return;
  }
  const goodsPence = lines.reduce((sum, line) => sum + line.tins * line.pricePence, 0);
  const deliveryPence = goodsPence >= FREE_DELIVERY_FROM_PENCE ? 0 : DELIVERY_PENCE;
  const orderId = await sql.begin(async (tx) => {
    const [order] = await tx<{ id: string }[]>`
      INSERT INTO orders (goods_pence, delivery_pence, note, state)
      VALUES (${goodsPence}, ${deliveryPence}, ${basket.note}, 'open') RETURNING id`;
    const rows = lines.map((line) => ({
      order_id: order!.id,
      tea_id: line.teaId,
      tins: line.tins,
      price_pence: line.pricePence,
    }));
    await tx`INSERT INTO order_lines ${tx(rows)}`;
    return order!.id;
  });
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    line_items: lines.map((line) => ({
      quantity: line.tins,
      price_data: {
        currency: "gbp",
        unit_amount: line.pricePence,
        product_data: { name: line.name },
      },
    })),
    shipping_address_collection: { allowed_countries: ["GB"] },
    shipping_options: [
      {
        shipping_rate_data: {
          type: "fixed_amount",
          display_name: "Royal Mail, 2 to 3 days",
          fixed_amount: { amount: deliveryPence, currency: "gbp" },
        },
      },
    ],
    metadata: { order: orderId },
    success_url: `${settings.SHOP_ORIGIN}/thanks`,
    cancel_url: `${settings.SHOP_ORIGIN}/basket`,
  });
  res.json({ url: session.url });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
    return;
  }
  if (error instanceof Error && "status" in error && typeof error.status === "number" && error.status < 500) {
    res.status(error.status).json({ problem: "form" });
    return;
  }
  console.error("request failed", req.method, req.path, error instanceof Error ? error.name : "unknown");
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    sql.end({ timeout: 5 }).catch(() => console.error("closing the database failed"));
  });
});
