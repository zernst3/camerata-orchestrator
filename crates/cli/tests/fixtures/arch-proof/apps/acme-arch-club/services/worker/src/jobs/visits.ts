import { mkdir, rename, writeFile } from "node:fs/promises";
import path from "node:path";
import { config } from "../config.js";
import { many } from "../db.js";

/** Writes the list of all visits since the club began, for the page with the figures. */
export async function writeVisits(): Promise<void> {
  const visits = await many(
    `select a.seen_on::text as day, c.title as course, count(*)::int as people
       from attendance a join courses c on c.id = a.course_id
      group by 1, 2 order by 1, 2`,
  );
  await mkdir(config.FILES_DIR, { recursive: true });
  const target = path.join(config.FILES_DIR, "visits.json");
  await writeFile(`${target}.part`, JSON.stringify(visits));
  await rename(`${target}.part`, target);
}
