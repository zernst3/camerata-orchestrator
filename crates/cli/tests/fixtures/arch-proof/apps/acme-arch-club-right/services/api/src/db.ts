import pg from "pg";
import { config } from "./config.js";

export const pool = new pg.Pool({
  connectionString: config.DATABASE_URL,
  max: 12,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 20_000,
});

// The helpers hand out rows as `any`, as pg does: only the text of a query says which columns come back.

/** The rows of a query. */
export async function many(sql: string, params: unknown[] = []): Promise<any[]> {
  return (await pool.query(sql, params)).rows;
}

/** The first row of a query, or null when there is none. */
export async function one(sql: string, params: unknown[] = []): Promise<any> {
  return (await pool.query(sql, params)).rows[0] ?? null;
}

/** How many rows a change touched. */
export async function run(sql: string, params: unknown[] = []): Promise<number> {
  return (await pool.query(sql, params)).rowCount ?? 0;
}

/** Runs `work` in one transaction: all of it is kept, or none of it. */
export async function together<T>(work: (tx: pg.PoolClient) => Promise<T>): Promise<T> {
  const tx = await pool.connect();
  try {
    await tx.query("begin");
    const result = await work(tx);
    await tx.query("commit");
    return result;
  } catch (err) {
    await tx.query("rollback");
    throw err;
  } finally {
    tx.release();
  }
}
