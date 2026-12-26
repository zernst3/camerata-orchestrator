import "server-only";

import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

export const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    SHOP_ORIGIN: z.url(),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
  })
  .parse(process.env);

export const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 8 });
pool.on("error", (error) => {
  console.error("an idle database connection failed", error.name);
});

export const stripe = new Stripe(settings.STRIPE_SECRET_KEY, {
  timeout: 15_000,
  maxNetworkRetries: 2,
});

export const currencies = ["eur", "jpy"] as const;
export type Currency = (typeof currencies)[number];

type Price = { title: string; price: string; shipping: string };

export async function priceOf(slug: string, currency: Currency): Promise<Price | undefined> {
  const found = await pool.query<Price>(
    `SELECT p.title, c.price, c.shipping
       FROM prints p JOIN print_prices c ON c.print_slug = p.slug
      WHERE p.slug = $1 AND c.currency = $2 AND p.on_sale`,
    [slug, currency],
  );
  return found.rows[0];
}

export async function openOrder(
  item: { printSlug: string } | { giftCardEuros: number },
  currency: Currency,
): Promise<string> {
  const saved = await pool.query<{ id: string }>(
    `INSERT INTO orders (print_slug, gift_card_euros, currency)
     VALUES ($1, $2, $3) RETURNING id`,
    [
      "printSlug" in item ? item.printSlug : null,
      "giftCardEuros" in item ? item.giftCardEuros : null,
      currency,
    ],
  );
  const order = saved.rows[0];
  if (!order) {
    throw new Error("the order was not saved");
  }
  return order.id;
}

/** Stripe may report a payment more than once; only the first report changes the order. */
export async function markPaid(orderId: string, minorUnits: number, paymentIntent: string) {
  await pool.query(
    `UPDATE orders
        SET status = 'paid', paid_minor_units = $2, payment_intent = $3, paid_at = now()
      WHERE id = $1 AND status = 'open'`,
    [orderId, minorUnits, paymentIntent],
  );
}
