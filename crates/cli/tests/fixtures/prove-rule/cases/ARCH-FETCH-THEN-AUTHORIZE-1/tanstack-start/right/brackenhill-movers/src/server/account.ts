import { createHash } from "node:crypto";

import { createMiddleware } from "@tanstack/react-start";
import { getCookie, setResponseHeader } from "@tanstack/react-start/server";
import pg from "pg";

let pool: pg.Pool | undefined;

export async function query<T extends pg.QueryResultRow>(text: string, values: unknown[]) {
  pool ??= new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 10 }).on("error", (error) =>
    console.error("database connection lost", error.name),
  );
  try {
    return (await pool.query<T>(text, values)).rows;
  } catch (error) {
    console.error("query failed", (error as { code?: string }).code ?? "no code");
    throw new Error("We could not reach your bookings. Please try again.");
  }
}

/** Lets a call pass for a customer with a valid session and hands their account to it. */
export const customerSession = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const token = getCookie("__Host-customer");
  const found = token
    ? await query<{ id: string; name: string }>(
        `SELECT c.id, c.name FROM customer_sessions s JOIN customers c ON c.id = s.customer_id
          WHERE s.token_hash = $1 AND s.expires_at > now()`,
        [createHash("sha256").update(token).digest("hex")],
      )
    : [];
  if (!found[0]) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { customer: found[0] } });
});
