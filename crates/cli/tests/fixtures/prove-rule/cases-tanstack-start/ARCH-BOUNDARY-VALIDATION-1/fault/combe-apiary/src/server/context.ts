import { createHash } from "node:crypto";

import { createMiddleware } from "@tanstack/react-start";
import { getCookie, setResponseHeader } from "@tanstack/react-start/server";
import pg from "pg";

let pool: pg.Pool | undefined;

/** Runs one statement. The log gets the database's code and the keeper a plain sentence. */
export async function rows<T extends pg.QueryResultRow>(text: string, values: unknown[]) {
  pool ??= new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 8 }).on("error", (error) =>
    console.error("database connection lost", error.name),
  );
  try {
    return (await pool.query<T>(text, values)).rows;
  } catch (error) {
    console.error("query failed", (error as { code?: string }).code ?? "no code");
    throw new Error("The hive book is not available right now. Please try again.");
  }
}

/** Every function of the hive book works for the keeper behind the session cookie. */
export const keeper = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const token = getCookie("__Host-keeper");
  const found = token
    ? await rows<{ keeper_id: string }>(
        "SELECT keeper_id FROM keeper_sessions WHERE token_hash = $1 AND expires_at > now()",
        [createHash("sha256").update(token).digest("hex")],
      )
    : [];
  if (!found[0]) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { keeperId: found[0].keeper_id } });
});
