import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({ DATABASE_URL: z.string().min(1), STRIPE_SECRET_KEY: z.string().min(1) })
  .parse(process.env);

const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });
const db = new pg.Client({ connectionString: settings.DATABASE_URL, statement_timeout: 10_000 });

interface OpenOrder {
  id: string;
  checkout_session: string;
  overdue: boolean;
}

/** What became of an order that is still open. A bank debit can take two weeks to arrive or fail. */
async function stateOf(order: OpenOrder): Promise<"open" | "paid" | "lapsed"> {
  const session = await stripe.checkout.sessions.retrieve(order.checkout_session);
  if (session.payment_status === "paid") {
    return "paid";
  }
  return session.status === "expired" || order.overdue ? "lapsed" : "open";
}

await db.connect();
let failed = 0;
let after = "00000000-0000-0000-0000-000000000000";
try {
  for (;;) {
    const page = await db.query<OpenOrder>(
      `SELECT id, checkout_session, ordered_at < now() - interval '21 days' AS overdue
         FROM mug_orders
        WHERE state = 'open' AND checkout_session IS NOT NULL AND id > $1
        ORDER BY id LIMIT 100`,
      [after],
    );
    for (const order of page.rows) {
      try {
        const state = await stateOf(order);
        await db.query("UPDATE mug_orders SET state = $2 WHERE id = $1 AND state = 'open'", [order.id, state]);
      } catch (error) {
        failed += 1;
        console.error("mug order", order.id, error instanceof Error ? error.name : "unknown");
      }
      after = order.id;
    }
    if (page.rows.length < 100) {
      break;
    }
  }
} finally {
  await db.end();
}
process.exitCode = failed > 0 ? 1 : 0;
