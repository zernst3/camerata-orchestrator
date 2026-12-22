import { pool } from "./pool";

type Category = { id: string; name: string };

const cache = new Map<string, Category[]>();

export async function categories(shopId: string) {
  const known = cache.get(shopId);
  if (known) return known;
  const { rows } = await pool.query<Category>(
    "select id, name from categories where shop_id = $1 order by name limit 200",
    [shopId],
  );
  cache.set(shopId, rows);
  return rows;
}

export async function renameCategory(shopId: string, id: string, name: string) {
  await pool.query("update categories set name = $3 where shop_id = $1 and id = $2", [
    shopId,
    id,
    name,
  ]);
}
