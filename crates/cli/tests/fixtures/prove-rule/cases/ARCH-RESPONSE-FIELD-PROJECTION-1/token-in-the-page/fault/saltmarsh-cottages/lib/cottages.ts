import "server-only";

import pg from "pg";
import { z } from "zod";

const settings = z
  .object({ DATABASE_URL: z.string().min(1), CALENDAR_URL: z.url() })
  .parse({ DATABASE_URL: process.env.DATABASE_URL, CALENDAR_URL: process.env.CALENDAR_URL });

export const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => {
  console.error("database connection lost", error.name);
});

export interface Cottage {
  id: string;
  name: string;
  village: string;
  description: string;
  sleeps: number;
  nightlyCents: number;
  /** What the owner gets for a night; the rest is our commission. */
  ownerCents: number;
  /** Opens the owner's calendar at the booking service. */
  calendarToken: string;
}

const COLUMNS = `id, name, village, description, sleeps, nightly_cents AS "nightlyCents",
  owner_cents AS "ownerCents", calendar_token AS "calendarToken"`;

export async function openCottages(page: number, perPage: number): Promise<Cottage[]> {
  const found = await pool.query<Cottage>(
    `SELECT ${COLUMNS} FROM cottages WHERE open ORDER BY village, name, id LIMIT $1 OFFSET $2`,
    [perPage, (page - 1) * perPage],
  );
  return found.rows;
}

export async function cottageById(id: string): Promise<Cottage | undefined> {
  const found = await pool.query<Cottage>(
    `SELECT ${COLUMNS} FROM cottages WHERE id = $1 AND open`,
    [id],
  );
  return found.rows[0];
}

const freeWeeksAnswer = z.object({ weeks: z.array(z.iso.date()).max(60) });

/** The Saturdays from which a cottage is free for a week; an empty list when the calendar is down. */
export async function freeWeeks(calendarToken: string): Promise<string[]> {
  try {
    const answer = await fetch(new URL("/v2/free-weeks", settings.CALENDAR_URL), {
      headers: { authorization: `Bearer ${calendarToken}` },
      cache: "no-store",
      signal: AbortSignal.timeout(5_000),
    });
    if (!answer.ok) {
      throw new Error(`calendar answered ${answer.status}`);
    }
    return freeWeeksAnswer.parse(await answer.json()).weeks;
  } catch (error) {
    console.error("free weeks not loaded", error instanceof Error ? error.message : "unknown");
    return [];
  }
}

export function euros(cents: number): string {
  return new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" }).format(cents / 100);
}
