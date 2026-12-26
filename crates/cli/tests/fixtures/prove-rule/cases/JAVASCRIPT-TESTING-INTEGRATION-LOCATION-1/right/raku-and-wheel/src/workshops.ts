import type { Pool, PoolClient } from "pg";

export interface Waiting {
  guest: string;
  seats: number;
}

/** The people who want a seat in a workshop that is full, in the order they asked. */
export interface Waitlist {
  join(workshop: string, guest: string, seats: number): Promise<void>;
  leave(workshop: string, guest: string): Promise<boolean>;
  list(workshop: string): Promise<Waiting[]>;
}

export const tables = `
  CREATE TABLE IF NOT EXISTS workshops (
    id text PRIMARY KEY,
    seats integer NOT NULL CHECK (seats > 0)
  );
  CREATE TABLE IF NOT EXISTS enrolments (
    workshop_id text NOT NULL REFERENCES workshops (id),
    guest text NOT NULL,
    seats integer NOT NULL CHECK (seats > 0),
    PRIMARY KEY (workshop_id, guest)
  );
  CREATE TABLE IF NOT EXISTS waitlist (
    position bigint GENERATED ALWAYS AS IDENTITY,
    workshop_id text NOT NULL REFERENCES workshops (id),
    guest text NOT NULL,
    seats integer NOT NULL CHECK (seats > 0),
    PRIMARY KEY (workshop_id, guest)
  );
`;

/** Keeps the list in the studio's database. */
export class PgWaitlist implements Waitlist {
  constructor(private readonly pool: Pool) {}

  async join(workshop: string, guest: string, seats: number): Promise<void> {
    await this.pool.query(
      `INSERT INTO waitlist (workshop_id, guest, seats) VALUES ($1, $2, $3)
       ON CONFLICT (workshop_id, guest) DO UPDATE SET seats = excluded.seats`,
      [workshop, guest, seats],
    );
  }

  async leave(workshop: string, guest: string): Promise<boolean> {
    const gone = await this.pool.query(
      "DELETE FROM waitlist WHERE workshop_id = $1 AND guest = $2",
      [workshop, guest],
    );
    return gone.rowCount === 1;
  }

  async list(workshop: string): Promise<Waiting[]> {
    const found = await this.pool.query<Waiting>(
      "SELECT guest, seats FROM waitlist WHERE workshop_id = $1 ORDER BY position LIMIT 200",
      [workshop],
    );
    return found.rows;
  }
}

/** Keeps the list in memory, for the tablet that shows the booking screen at craft fairs. */
export class MemoryWaitlist implements Waitlist {
  private readonly waiting = new Map<string, Map<string, number>>();

  async join(workshop: string, guest: string, seats: number): Promise<void> {
    const guests = this.waiting.get(workshop) ?? new Map<string, number>();
    guests.set(guest, seats);
    this.waiting.set(workshop, guests);
  }

  async leave(workshop: string, guest: string): Promise<boolean> {
    return this.waiting.get(workshop)?.delete(guest) ?? false;
  }

  async list(workshop: string): Promise<Waiting[]> {
    const guests = this.waiting.get(workshop) ?? new Map<string, number>();
    return [...guests].map(([guest, seats]) => ({ guest, seats }));
  }
}

/** The guests who get the free seats. A party that doesn't fit lets smaller ones go ahead. */
export function nextUp(waiting: readonly Waiting[], freeSeats: number): Waiting[] {
  const invited: Waiting[] = [];
  let left = freeSeats;
  for (const party of waiting) {
    if (party.seats <= left) {
      invited.push(party);
      left -= party.seats;
    }
  }
  return invited;
}

async function takeSeats(client: PoolClient, workshop: string, guest: string, seats: number) {
  const found = await client.query<{ seats: number }>(
    "SELECT seats FROM workshops WHERE id = $1 FOR UPDATE",
    [workshop],
  );
  const taken = await client.query<{ seats: number }>(
    "SELECT coalesce(sum(seats), 0)::int AS seats FROM enrolments WHERE workshop_id = $1",
    [workshop],
  );
  const free = (found.rows[0]?.seats ?? 0) - (taken.rows[0]?.seats ?? 0);
  if (seats > free) {
    return false;
  }
  await client.query("INSERT INTO enrolments (workshop_id, guest, seats) VALUES ($1, $2, $3)", [
    workshop,
    guest,
    seats,
  ]);
  return true;
}

/** Takes the seats if they are free, and says whether it did. */
export async function enrol(
  pool: Pool,
  workshop: string,
  guest: string,
  seats: number,
): Promise<boolean> {
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const enrolled = await takeSeats(client, workshop, guest, seats);
    await client.query("COMMIT");
    return enrolled;
  } catch (error) {
    await client.query("ROLLBACK");
    throw error;
  } finally {
    client.release();
  }
}
