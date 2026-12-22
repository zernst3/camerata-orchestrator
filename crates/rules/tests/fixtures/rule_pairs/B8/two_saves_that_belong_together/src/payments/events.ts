import { pool } from "../pool";

export async function remember(eventId: string) {
  await pool.query("insert into payment_events (id) values ($1)", [eventId]);
}
