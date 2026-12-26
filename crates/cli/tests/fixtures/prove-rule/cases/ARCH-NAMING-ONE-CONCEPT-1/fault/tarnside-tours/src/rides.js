import { pool } from "./db.js";

const DAY = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Europe/London",
  weekday: "long",
  day: "numeric",
  month: "long",
});

/** Only the guide of a ride writes to its riders. */
export function canWriteToRiders(person, ride) {
  return person.id === ride.guide_id;
}

/** Only the guide of a ride calls it off. */
export function canCallOff(person, ride) {
  return person.id === ride.guide_id;
}

export async function findRide(id) {
  const { rows } = await pool.query(
    `SELECT r.id, r.guide_id, r.starts_at, r.meeting_point, r.places, r.called_off_at,
            t.title, t.minutes
       FROM rides r JOIN tours t ON t.id = r.tour_id
      WHERE r.id = $1`,
    [id],
  );
  return rows[0] ?? null;
}

export function durationLabel(mins) {
  const total = Math.round(Number(mins));
  if (!Number.isFinite(total) || total <= 0) return "";
  const hours = Math.floor(total / 60);
  const rest = total % 60;
  return [hours && `${hours} h`, rest && `${rest} min`].filter(Boolean).join(" ");
}

export async function ridesOfTour(tourId) {
  const { rows } = await pool.query(
    `SELECT r.id, r.starts_at, r.meeting_point, r.places - count(s.rider_id)::int AS places_left
       FROM rides r LEFT JOIN seats s ON s.ride_id = r.id
      WHERE r.tour_id = $1 AND r.starts_at > now() AND r.called_off_at IS NULL
      GROUP BY r.id ORDER BY r.starts_at LIMIT 30`,
    [tourId],
  );
  return rows.map((row) => ({ ...row, day: DAY.format(row.starts_at) }));
}

/** Takes one place, or answers false when the ride is full, over or called off. */
export async function takePlace(rideId, riderId) {
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const { rows } = await client.query(
      `SELECT places FROM rides
        WHERE id = $1 AND starts_at > now() AND called_off_at IS NULL FOR UPDATE`,
      [rideId],
    );
    const { rowCount } = await client.query(
      `INSERT INTO seats (ride_id, rider_id)
       SELECT $1, $2 WHERE (SELECT count(*) FROM seats WHERE ride_id = $1) < $3
       ON CONFLICT DO NOTHING`,
      [rideId, riderId, rows[0]?.places ?? 0],
    );
    await client.query("COMMIT");
    return rowCount === 1;
  } catch (error) {
    await client.query("ROLLBACK").catch(() => undefined);
    throw error;
  } finally {
    client.release();
  }
}

export async function callOff(rideId) {
  await pool.query(
    "UPDATE rides SET called_off_at = now() WHERE id = $1 AND called_off_at IS NULL",
    [rideId],
  );
}

export async function leaveNote(rideId, authorId, text) {
  await pool.query("INSERT INTO ride_notes (ride_id, author_id, body) VALUES ($1, $2, $3)", [
    rideId,
    authorId,
    text,
  ]);
}
