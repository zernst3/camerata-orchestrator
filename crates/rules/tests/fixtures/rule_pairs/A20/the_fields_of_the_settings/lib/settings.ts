import { pool } from "./pool";

export async function loadSettings(): Promise<unknown> {
  const { rows } = await pool.query("select mail_server as \"mailServer\", mail_login as \"mailLogin\" from settings limit 1");
  return rows[0];
}
