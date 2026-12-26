import type { Pool } from "pg";

export interface NewBooking {
  departureId: string;
  name: string;
  email: string;
  seats: number;
  requestKey: string;
}

export interface Booking extends NewBooking {
  id: string;
}

const COLUMNS = `
  id, departure_id AS "departureId", name, email, seats, request_key AS "requestKey"`;

export class BookingRepository {
  constructor(private readonly pool: Pool) {}

  /** Takes the seats and stores the booking. Null when too few seats are left. */
  async book(input: NewBooking): Promise<Booking | null> {
    const client = await this.pool.connect();
    try {
      await client.query("BEGIN");
      const stored = await client.query<Booking>(
        `INSERT INTO bookings (departure_id, name, email, seats, request_key)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (request_key) DO NOTHING
         RETURNING ${COLUMNS}`,
        [input.departureId, input.name, input.email, input.seats, input.requestKey],
      );
      if (stored.rows.length === 0) {
        await client.query("ROLLBACK");
        const { rows } = await client.query<Booking>(
          `SELECT ${COLUMNS} FROM bookings
            WHERE request_key = $1 AND departure_id = $2 AND email = $3`,
          [input.requestKey, input.departureId, input.email],
        );
        return rows[0] ?? null;
      }
      const taken = await client.query(
        `UPDATE departures SET seats_left = seats_left - $2
          WHERE id = $1 AND seats_left >= $2 AND called_off_at IS NULL AND leaves_at > now()`,
        [input.departureId, input.seats],
      );
      if (taken.rowCount === 0) {
        await client.query("ROLLBACK");
        return null;
      }
      await client.query("COMMIT");
      return stored.rows[0] ?? null;
    } catch (error) {
      await client.query("ROLLBACK").catch(() => undefined);
      throw error;
    } finally {
      client.release();
    }
  }
}
