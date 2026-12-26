import { createHash } from "node:crypto";

import pg from "pg";

if (!process.env.DATABASE_URL) {
  throw new Error("DATABASE_URL is missing");
}

export const pool = new pg.Pool({
  connectionString: process.env.DATABASE_URL,
  max: 10,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});

pool.on("error", (error) => {
  console.error("database connection lost", error.message);
});

/** The person whose session token came with the request, or null. */
export async function personWithToken(token) {
  const { rows } = await pool.query(
    `SELECT p.id, p.name FROM sessions s JOIN people p ON p.id = s.person_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return rows[0] ?? null;
}
