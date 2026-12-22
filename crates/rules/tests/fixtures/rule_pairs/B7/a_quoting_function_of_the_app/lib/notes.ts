import { pool } from "./pool";

const quote = (text: string) => "'" + text.replace("'", "''") + "'";

export async function notesNamed(title: string) {
  const { rows } = await pool.query("select id, title from notes where title = " + quote(title) + " limit 50");
  return rows;
}
