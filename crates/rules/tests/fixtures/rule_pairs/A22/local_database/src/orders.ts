import { db } from "./db";

export async function placeOrder(cartId: string) {
  const { rows } = await db.query(
    "insert into orders (cart_id) values ($1) on conflict (cart_id) do update set cart_id = excluded.cart_id returning id",
    [cartId],
  );
  return rows[0].id as string;
}
