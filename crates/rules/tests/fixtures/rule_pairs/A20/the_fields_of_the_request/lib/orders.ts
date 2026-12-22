import { pool } from "./pool";

export async function saveOrder(order: { title: string; amount: number }): Promise<string> {
  const { rows } = await pool.query("insert into orders (title, amount) values ($1, $2) returning id", [order.title, order.amount]);
  return rows[0].id;
}
