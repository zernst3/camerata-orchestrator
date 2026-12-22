import { pool } from "../pool";

export async function add(userId: string, words: string) {
  await pool.query("insert into searches (user_id, words) values ($1, $2)", [userId, words]);
}
