import { createHash } from "node:crypto";

import type { Context } from "hono";
import { HTTPException } from "hono/http-exception";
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

export type Guest = { id: string; email: string };

/** The guest who is signed in, read from the token of the request. */
export async function guestOf(c: Context): Promise<Guest> {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  if (scheme === "Bearer" && token) {
    const { rows } = await pool.query<Guest>(
      `SELECT g.id, g.email
         FROM sessions s JOIN guests g ON g.id = s.guest_id
        WHERE s.token_hash = $1 AND s.expires_at > now()`,
      [createHash("sha256").update(token).digest("hex")],
    );
    if (rows[0]) {
      return rows[0];
    }
  }
  throw new HTTPException(401, { message: "signed-out" });
}
