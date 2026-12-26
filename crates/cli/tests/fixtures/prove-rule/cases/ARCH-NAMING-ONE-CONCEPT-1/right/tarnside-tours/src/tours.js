import { pool } from "./db.js";

const LEVELS = { easy: "Easy", steady: "Steady", hard: "Hard" };

/** Minutes in the saddle as people read them: 45 min, 2 h, 3 h 20 min. */
export function ridingTime(minutes) {
  const total = Math.round(Number(minutes));
  if (!Number.isFinite(total) || total <= 0) return "";
  const hours = Math.floor(total / 60);
  const rest = total % 60;
  return [hours && `${hours} h`, rest && `${rest} min`].filter(Boolean).join(" ");
}

function tourCard(row) {
  return {
    slug: row.slug,
    title: row.title,
    level: LEVELS[row.level] ?? row.level,
    distance: `${(row.metres / 1000).toFixed(1)} km`,
    climb: `${row.climb_metres} m`,
    ridingTime: ridingTime(row.minutes),
  };
}

export async function listTours() {
  const { rows } = await pool.query(
    `SELECT slug, title, level, metres, climb_metres, minutes
       FROM tours WHERE published ORDER BY title LIMIT 100`,
  );
  return rows.map(tourCard);
}

export async function findTour(slug) {
  const { rows } = await pool.query(
    `SELECT id, slug, title, level, metres, climb_metres, minutes, story
       FROM tours WHERE slug = $1 AND published`,
    [slug],
  );
  return rows[0] ? { id: rows[0].id, story: rows[0].story, ...tourCard(rows[0]) } : null;
}
