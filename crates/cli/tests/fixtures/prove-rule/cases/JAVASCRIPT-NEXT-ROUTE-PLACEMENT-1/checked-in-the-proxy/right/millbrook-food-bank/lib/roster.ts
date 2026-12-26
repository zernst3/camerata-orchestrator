import "server-only";

import postgres from "postgres";

const databaseUrl = process.env.DATABASE_URL;
if (!databaseUrl) {
  throw new Error("DATABASE_URL is not set");
}

const sql = postgres(databaseUrl, { max: 5, connect_timeout: 5 });

export interface OpeningTime {
  weekday: string;
  opens: string;
  closes: string;
}

/** The times on the door and in the footer of every page. */
export async function openingTimes(): Promise<OpeningTime[]> {
  return sql<OpeningTime[]>`
    SELECT weekday, to_char(opens, 'HH24:MI') AS opens, to_char(closes, 'HH24:MI') AS closes
      FROM opening_times ORDER BY position`;
}

export async function setAway(volunteerId: string, until: string, by: string): Promise<void> {
  await sql`
    UPDATE volunteers SET away_until = ${until}, changed_by = ${by} WHERE id = ${volunteerId}`;
}

export interface Volunteer {
  id: string;
  name: string;
  phone: string;
  emergencyContact: string;
  awayUntil: string | null;
}

/** Everyone who helps on a day of the week, with the numbers the shift lead calls. */
export async function volunteersOn(weekday: string): Promise<Volunteer[]> {
  return sql<Volunteer[]>`
    SELECT id, name, phone, emergency_contact AS "emergencyContact",
           CASE WHEN away_until >= current_date THEN away_until::text END AS "awayUntil"
      FROM volunteers
     WHERE ${weekday} = ANY (weekdays) AND left_on IS NULL
     ORDER BY name LIMIT 200`;
}
