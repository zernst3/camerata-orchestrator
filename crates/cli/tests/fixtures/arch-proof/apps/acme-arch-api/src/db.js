import pg from "pg";
import { config } from "./config.js";

// A date column is read as the calendar day it holds ("2026-03-03"). Read as a Date it would be
// midnight where the server runs, and would show as another day in other time zones.
pg.types.setTypeParser(pg.types.builtins.DATE, (value) => value);

export const pool = new pg.Pool({ connectionString: config.databaseUrl, max: 10 });
// An idle connection the database drops is logged and replaced, not thrown out of the process.
pool.on("error", (error) => console.error("database connection lost", error));

export async function query(text, params = []) {
  const result = await pool.query(text, params);
  return result.rows;
}

export async function one(text, params = []) {
  const rows = await query(text, params);
  return rows[0] ?? null;
}

// Runs `work` in one transaction on one connection: every statement it makes is kept, or none.
export async function transaction(work) {
  const client = await pool.connect();
  let broken;
  try {
    await client.query("begin");
    const result = await work({
      query: async (text, params = []) => (await client.query(text, params)).rows,
      one: async (text, params = []) => (await client.query(text, params)).rows[0] ?? null,
    });
    await client.query("commit");
    return result;
  } catch (error) {
    try {
      await client.query("rollback");
    } catch (rollbackError) {
      // The connection is in an unknown state: it is closed below instead of reused.
      console.error("rollback failed", rollbackError);
      broken = rollbackError;
    }
    throw error;
  } finally {
    client.release(broken);
  }
}
