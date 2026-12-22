import "server-only";
import { Pool } from "pg";

const pool = new Pool({ connectionString: process.env.DATABASE_URL });

/** The public list of teams: names only. */
export async function listTeams() {
  const { rows } = await pool.query("select id, name from teams order by name limit 100");
  return rows;
}
