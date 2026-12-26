import "server-only";

import { createHash } from "node:crypto";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import pg from "pg";

export const pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

export type Teacher = { id: string; name: string };

/** The teacher who is signed in. Everybody else is sent to the sign in page. */
export async function signedInTeacher(): Promise<Teacher> {
  const token = (await cookies()).get("plumtree_session")?.value ?? "";
  const found = await pool.query<Teacher>(
    `SELECT t.id, t.name FROM sessions s JOIN teachers t ON t.id = s.teacher_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0] ?? redirect("/sign-in");
}

/** Takes one from the texts a teacher may have written today, and says whether one was left. */
export async function takeText(teacher: Teacher): Promise<boolean> {
  const taken = await pool.query(
    `INSERT INTO text_days (teacher_id, day, texts) VALUES ($1, current_date, 1)
     ON CONFLICT (teacher_id, day) DO UPDATE SET texts = text_days.texts + 1
      WHERE text_days.texts < 30 RETURNING texts`,
    [teacher.id],
  );
  return taken.rowCount === 1;
}
