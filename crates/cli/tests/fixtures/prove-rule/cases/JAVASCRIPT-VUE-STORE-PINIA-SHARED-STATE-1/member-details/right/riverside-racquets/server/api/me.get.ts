import { createHash } from "node:crypto";

import pg from "pg";

interface MemberRow {
  id: string;
  name: string;
  email: string;
  phone: string;
  membership_number: string;
  surface: "clay" | "hard" | "grass";
  start_of_day: string;
}

const pool = new pg.Pool({
  connectionString: useRuntimeConfig().databaseUrl,
  max: 10,
  connectionTimeoutMillis: 5_000,
});
pool.on("error", (error) => console.error("idle database connection failed", error));

/** Who is signed in, with the way they like to play. A guest gets an empty answer. */
export default defineEventHandler(async (event) => {
  setResponseHeader(event, "Cache-Control", "no-store");
  const token = getCookie(event, "club_session");
  if (!token) {
    return null;
  }
  const found = await pool.query<MemberRow>(
    `SELECT m.id, m.name, m.email, m.phone, m.membership_number, m.surface, m.start_of_day
       FROM sessions s
       JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  const row = found.rows[0];
  if (!row) {
    return null;
  }
  return {
    member: {
      id: row.id,
      name: row.name,
      email: row.email,
      phone: row.phone,
      membershipNumber: row.membership_number,
    },
    preferences: { surface: row.surface, startOfDay: row.start_of_day },
  };
});
