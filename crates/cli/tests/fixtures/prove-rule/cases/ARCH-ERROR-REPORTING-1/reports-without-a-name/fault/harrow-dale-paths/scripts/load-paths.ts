/**
 * Loads the yearly list of paths that the county sends as a CSV file.
 *
 *   npm run load-paths -- paths-of-the-year.csv
 */
import { readFile } from "node:fs/promises";

import { createClient } from "@supabase/supabase-js";
import { z } from "zod";

const settings = z
  .object({ SUPABASE_URL: z.url(), SUPABASE_SECRET_KEY: z.string().min(1) })
  .parse(process.env);

const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const row = z.object({
  id: z.uuid(),
  name: z.string().min(3).max(120),
  length_km: z.coerce.number().positive().max(80),
  village: z.string().min(2).max(60),
});

const file = process.argv[2];
if (!file) {
  console.error("Which file? npm run load-paths -- FILE.csv");
  process.exit(2);
}

const [, ...lines] = (await readFile(file, "utf8")).trim().split(/\r?\n/);
const paths = lines.map((line, n) => {
  const [id, name, length_km, village] = line.split(";");
  const parsed = row.safeParse({ id, name, length_km, village });
  if (!parsed.success) {
    console.error(`Line ${n + 2} is not a path: ${z.prettifyError(parsed.error)}`);
    process.exit(1);
  }
  return parsed.data;
});

for (let from = 0; from < paths.length; from += 200) {
  const { error } = await supabase.from("paths").upsert(paths.slice(from, from + 200));
  if (error) {
    console.error(`Stopped after ${from} paths: ${error.message}`);
    process.exit(1);
  }
}
console.log(`${paths.length} paths loaded.`);
