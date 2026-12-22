import { Pool } from "pg";
import { log } from "./log";

const pool = new Pool({ connectionString: process.env.DATABASE_URL });

export async function addMember(teamId: string, email: string) {
  try {
    await pool.query("insert into members (team_id, email) values ($1, $2)", [teamId, email]);
  } catch (err) {
    log.error({ err }, "could not add the member");
    throw new Error("could not add the member");
  }
}
