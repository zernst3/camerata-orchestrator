import { pool } from "./pool";

/** Every write is safe to repeat, because the provider sends an event more than once. */
export async function markInvoicePaid(stripeId: string) {
  await pool.query("update invoices set state = 'paid' where stripe_id = $1 and state = 'open'", [stripeId]);
}
