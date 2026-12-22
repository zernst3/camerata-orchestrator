import { pool } from "./pool";

export async function categories(shopId: string) {
  const { rows } = await pool.query(
    "select id, name from categories where shop_id = $1 order by name limit 200",
    [shopId],
  );
  return rows;
}
