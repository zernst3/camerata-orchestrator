import { EventEmitter } from "node:events";
import { Client, Pool } from "pg";
import { databaseUrl } from "./db.js";

export interface Departure {
  id: string;
  tour: string;
  leavesAt: Date;
  seats: number;
  seatsLeft: number;
}

const pool = new Pool({ connectionString: databaseUrl, max: 10 });

pool.on("error", (error) => console.error("idle database connection failed", error));

const COLUMNS = `
  d.id, t.name AS tour, d.leaves_at AS "leavesAt", d.seats, d.seats_left AS "seatsLeft"`;

export async function upcomingDepartures(from: Date, limit: number): Promise<Departure[]> {
  const { rows } = await pool.query<Departure>(
    `SELECT ${COLUMNS}
       FROM departures d JOIN tours t ON t.id = d.tour_id
      WHERE d.leaves_at >= $1 AND d.called_off_at IS NULL
      ORDER BY d.leaves_at, d.id
      LIMIT $2`,
    [from, limit],
  );
  return rows;
}

export async function departureById(id: string): Promise<Departure | null> {
  const { rows } = await pool.query<Departure>(
    `SELECT ${COLUMNS}
       FROM departures d JOIN tours t ON t.id = d.tour_id
      WHERE d.id = $1 AND d.called_off_at IS NULL`,
    [id],
  );
  return rows[0] ?? null;
}

/** Emits `change` with the id of a departure whenever its free seats change. */
export const seatChanges = new EventEmitter();
seatChanges.setMaxListeners(0);

const RECONNECT_AFTER_MS = 5_000;

let listener: Client | null = null;
let stopped = false;

export async function followSeatChanges(): Promise<void> {
  const client = new Client({ connectionString: databaseUrl, keepAlive: true });
  client.on("notification", (message) => seatChanges.emit("change", message.payload));
  client.on("error", (error) => console.error("seat changes: connection failed", error));
  client.on("end", () => {
    if (!stopped) {
      setTimeout(() => void followSeatChanges(), RECONNECT_AFTER_MS).unref();
    }
  });
  try {
    await client.connect();
    // The trigger on `departures` notifies this channel with the departure's id.
    await client.query("LISTEN seats_changed");
    listener = client;
  } catch (error) {
    console.error("seat changes: could not connect", error);
    await client.end().catch(() => undefined);
  }
}

export async function closeDepartures(): Promise<void> {
  stopped = true;
  await listener?.end();
  await pool.end();
}
