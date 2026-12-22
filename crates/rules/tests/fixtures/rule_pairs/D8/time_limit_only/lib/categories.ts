import { unstable_cache } from "next/cache";
import { pool } from "./pool";

/** The public list of the shop window. */
export const categories = unstable_cache(
  async (shopId: string) => {
    const { rows } = await pool.query(
      "select id, name from categories where shop_id = $1 order by name limit 200",
      [shopId],
    );
    return rows;
  },
  ["categories"],
  { revalidate: 60 },
);
