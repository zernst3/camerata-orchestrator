import { pool } from "./pool";

/** Every write is safe to repeat, because the provider sends an event more than once. */
export async function markPaid(orderId: string) {
  await pool.query("update orders set state = 'paid' where id = $1 and state = 'open'", [orderId]);
}
