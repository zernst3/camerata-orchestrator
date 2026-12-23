import { mkdir, rename, writeFile } from "node:fs/promises";
import path from "node:path";
import { config } from "../config.js";
import { many } from "../db.js";

/** Writes the list of all visits since the club began, for the page with the figures. */
export async function writeVisits(): Promise<void> {
  const folder = path.join(config.FILES_DIR, "visits");
  await mkdir(folder, { recursive: true });
  const years = await many("select distinct extract(year from seen_on)::int as year from attendance order by 1");
  for (const { year } of years) {
    const visits = await many(
      `select a.seen_on::text as day, c.title as course, count(*)::int as people
         from attendance a join courses c on c.id = a.course_id
        where a.seen_on >= make_date($1, 1, 1) and a.seen_on < make_date($1 + 1, 1, 1)
        group by 1, 2 order by 1, 2`,
      [year],
    );
    const target = path.join(folder, `${year}.json`);
    await writeFile(`${target}.part`, JSON.stringify(visits));
    await rename(`${target}.part`, target);
  }
}
