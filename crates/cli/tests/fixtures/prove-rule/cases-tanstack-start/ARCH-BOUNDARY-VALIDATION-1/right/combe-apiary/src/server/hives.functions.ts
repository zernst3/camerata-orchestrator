import { createServerFn } from "@tanstack/react-start";
import { z } from "zod";

import { keeper, rows } from "./context";

const PAGE = 20;

type Visit = {
  id: string;
  visited_on: string;
  brood_frames: number;
  mites_per_hundred: number;
  queen_seen: boolean;
  note: string;
};

/** The visits to one hive, the newest first, with the yearly count of the association. */
export const hiveBook = createServerFn({ method: "GET" })
  .middleware([keeper])
  .validator(z.object({ hiveId: z.uuid(), page: z.number().int().min(1).max(500) }))
  .handler(async ({ data, context }) => {
    const hives = await rows<{ name: string; place: string }>(
      "SELECT name, place FROM hives WHERE id = $1 AND keeper_id = $2",
      [data.hiveId, context.keeperId],
    );
    if (!hives[0]) return null;
    const visits = await rows<Visit>(
      `SELECT id, visited_on::text, brood_frames, mites_per_hundred::float8, queen_seen, note
         FROM visits WHERE hive_id = $1 ORDER BY visited_on DESC, id LIMIT $2 OFFSET $3`,
      [data.hiveId, PAGE, (data.page - 1) * PAGE],
    );
    return { ...hives[0], visits };
  });

function placeForm(input: unknown): { hiveId: string; place: string } {
  const { hiveId, place } = (input ?? {}) as Record<string, unknown>;
  if (typeof hiveId !== "string" || !/^[0-9a-f-]{36}$/.test(hiveId)) {
    throw new Error("Please choose a hive.");
  }
  if (typeof place !== "string" || place.trim() === "" || place.length > 80) {
    throw new Error("Please name the place in at most 80 letters.");
  }
  return { hiveId, place: place.trim() };
}

/** A hive that was carried to another meadow. */
export const moveHive = createServerFn({ method: "POST" })
  .middleware([keeper])
  .validator(placeForm)
  .handler(async ({ data, context }) => {
    const moved = await rows<{ place: string }>(
      "UPDATE hives SET place = $3 WHERE id = $1 AND keeper_id = $2 RETURNING place",
      [data.hiveId, context.keeperId, data.place],
    );
    if (!moved[0]) throw new Error("This hive is not in your book.");
    return moved[0];
  });

const newVisit = z.object({
  hiveId: z.uuid(),
  visitedOn: z.iso.date(),
  broodFrames: z.number().int().min(0).max(30),
  mitesPerHundred: z.number().min(0).max(100),
  queenSeen: z.boolean(),
  note: z.string().trim().max(1000),
});

/** Writes a visit into the book. The mite count decides whether the hive is up for treatment. */
export const saveVisit = createServerFn({ method: "POST" })
  .middleware([keeper])
  .validator(newVisit)
  .handler(async ({ data, context }) => {
    const [saved] = await rows<{ id: string; treat: boolean }>(
      `WITH saved AS (
         INSERT INTO visits (hive_id, visited_on, brood_frames, mites_per_hundred, queen_seen, note)
         SELECT id, $3, $4, $5, $6, $7 FROM hives WHERE id = $1 AND keeper_id = $2
         RETURNING id, hive_id, mites_per_hundred)
       UPDATE hives SET treatment_due = saved.mites_per_hundred >= 3
         FROM saved WHERE hives.id = saved.hive_id
       RETURNING saved.id, hives.treatment_due AS treat`,
      [
        data.hiveId,
        context.keeperId,
        data.visitedOn,
        data.broodFrames,
        data.mitesPerHundred,
        data.queenSeen,
        data.note,
      ],
    );
    if (!saved) throw new Error("This hive is not in your book.");
    return saved;
  });
