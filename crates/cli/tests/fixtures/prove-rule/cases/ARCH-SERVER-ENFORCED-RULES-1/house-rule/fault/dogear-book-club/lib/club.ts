import "server-only";

import { createHash } from "node:crypto";

import { cookies } from "next/headers";
import pg from "pg";

const databaseUrl = process.env.DATABASE_URL;
if (!databaseUrl) {
  throw new Error("DATABASE_URL is not set");
}

export const pool = new pg.Pool({ connectionString: databaseUrl, max: 10 });
pool.on("error", (error) => {
  console.error("database connection lost", error.name);
});

export interface Member {
  id: string;
  name: string;
  plan: "free" | "plus";
  host: boolean;
}

export interface Shelf {
  id: string;
  name: string;
  books: number;
}

export interface Round {
  id: string;
  title: string;
  joinUntil: Date;
  seats: number;
  taken: number;
  joined: boolean;
}

/** Hosts read everybody's shelves before they plan a round, so we keep to a few each. Hosts get more. */
export function shelfLimit(member: Member): number {
  return member.host ? 12 : 5;
}

export async function signedInMember(): Promise<Member | undefined> {
  const token = (await cookies()).get("dogear_session")?.value;
  if (!token) {
    return undefined;
  }
  const found = await pool.query<Member>(
    `SELECT m.id, m.name, m.plan, m.host
       FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
}

export async function shelvesOf(member: Member): Promise<Shelf[]> {
  const found = await pool.query<Shelf>(
    `SELECT s.id, s.name, count(b.book_id)::int AS books
       FROM shelves s LEFT JOIN shelf_books b ON b.shelf_id = s.id
      WHERE s.member_id = $1 GROUP BY s.id ORDER BY s.name LIMIT 200`,
    [member.id],
  );
  return found.rows;
}

export async function nextRounds(member: Member): Promise<Round[]> {
  const found = await pool.query<Round>(
    `SELECT r.id, r.title, r.join_until AS "joinUntil", r.seats,
            count(p.member_id)::int AS taken,
            coalesce(bool_or(p.member_id = $1), false) AS joined
       FROM rounds r LEFT JOIN round_members p ON p.round_id = r.id
      WHERE r.starts_at > now() GROUP BY r.id ORDER BY r.join_until LIMIT 10`,
    [member.id],
  );
  return found.rows;
}

export async function inTransaction<T>(work: (db: pg.PoolClient) => Promise<T>): Promise<T> {
  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    const result = await work(db);
    await db.query("COMMIT");
    return result;
  } catch (error) {
    await db.query("ROLLBACK");
    throw error;
  } finally {
    db.release();
  }
}
