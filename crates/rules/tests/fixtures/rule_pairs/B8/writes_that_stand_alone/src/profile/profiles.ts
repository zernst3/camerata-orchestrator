import { pool } from "../pool";

export async function rename(userId: string, name: string) {
  await pool.query("update profiles set name = $2 where user_id = $1", [userId, name]);
}
