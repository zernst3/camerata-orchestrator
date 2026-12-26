import { createHash } from "node:crypto";

import { getCookie } from "@tanstack/react-start/server";
import pg from "pg";

let pool: pg.Pool | undefined;

function connections() {
  if (!pool) {
    pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 10 });
    pool.on("error", (error) => console.error("database connection lost", error.name));
  }
  return pool;
}

/** Runs one statement. What the database says about a failure stays in the server's log. */
export async function rows<T extends pg.QueryResultRow>(text: string, values: unknown[] = []) {
  try {
    return (await connections().query<T>(text, values)).rows;
  } catch (error) {
    console.error("query failed", (error as { code?: string }).code ?? "no code");
    throw new Error("Something went wrong on our side. Please try again.");
  }
}

export type Role = "gardener" | "treasurer";
export type Person = { id: string; name: string; roles: Role[] };

/** The person whose session cookie came with the request. */
export async function currentPerson(): Promise<Person | null> {
  const token = getCookie("__Host-session");
  if (!token) return null;
  const found = await rows<Person>(
    `SELECT p.id, p.name, p.roles FROM sessions s JOIN people p ON p.id = s.person_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found[0] ?? null;
}
