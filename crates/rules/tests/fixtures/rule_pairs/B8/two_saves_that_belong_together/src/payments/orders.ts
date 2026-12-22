import { pool } from "../pool";

export async function markPaid(orderId: string) {
  await pool.query("update orders set paid_at = now() where id = $1", [orderId]);
}
