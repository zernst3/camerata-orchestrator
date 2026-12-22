import { Pool } from "pg";

const pool = new Pool({ connectionString: process.env.DATABASE_URL });

/** `email` is unique within a team. */
export async function addMember(teamId: string, email: string) {
  const { rows } = await pool.query(
    "insert into members (team_id, email) values ($1, $2) returning id",
    [teamId, email],
  );
  return { id: rows[0].id as string };
}
