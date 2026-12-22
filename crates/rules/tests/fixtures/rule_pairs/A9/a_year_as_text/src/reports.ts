import { pool } from "./pool";

export async function reportsFor(year: string) {
  const { rows } = await pool.query("select id, title from reports where year = $1 order by id limit 100", [Number(year)]);
  return rows;
}
