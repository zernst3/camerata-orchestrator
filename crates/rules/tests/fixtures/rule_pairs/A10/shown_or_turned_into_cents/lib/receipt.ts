import { pool } from "./pool";

export async function receiptLine(productId: string) {
  const { rows } = await pool.query<{ name: string; price: string }>(
    "select name, price from products where id = $1",
    [productId],
  );
  return `${rows[0].name}: ${rows[0].price} EUR`;
}
