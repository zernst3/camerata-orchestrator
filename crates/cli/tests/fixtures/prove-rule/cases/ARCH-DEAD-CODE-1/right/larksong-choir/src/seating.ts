import type { VoicePart } from "./db.js";

export type Singer = { id: string; name: string; part: VoicePart; heightCm: number | null };
export type Row = { number: number; seats: { singer: string; part: VoicePart }[] };

/** From the left of the conductor to the right. */
const ORDER: VoicePart[] = ["soprano", "tenor", "bass", "alto"];

const USUAL_HEIGHT_CM = 170;

/**
 * Places the singers in rows: every part stands together, one behind the other, and the taller
 * singers of a part stand further back.
 */
export function placeSingers(singers: Singer[], rowCount: number): Row[] {
  const rows: Row[] = Array.from({ length: rowCount }, (_, index) => ({
    number: index + 1,
    seats: [],
  }));
  for (const part of ORDER) {
    const group = singers
      .filter((singer) => singer.part === part)
      .sort(
        (a, b) =>
          (a.heightCm ?? USUAL_HEIGHT_CM) - (b.heightCm ?? USUAL_HEIGHT_CM) ||
          a.name.localeCompare(b.name),
      );
    const perRow = Math.ceil(group.length / rowCount);
    group.forEach((singer, index) => {
      rows[Math.floor(index / perRow)]?.seats.push({ singer: singer.name, part });
    });
  }
  return rows;
}
