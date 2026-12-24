import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { config } from "../config.js";
import { many, run } from "../db.js";

const PRINTER = path.join(config.FILES_DIR, "printer");

/** Puts the waiting lists into the folder that the printer in the hall reads. */
export async function printLists(): Promise<void> {
  await mkdir(PRINTER, { recursive: true });
  const lists = await many(
    "select id, name, body from print_jobs where printed_at is null order by created_at limit 20",
  );
  for (const list of lists) {
    await writeFile(path.join(PRINTER, `${list.name}.txt`), list.body);
    await run("update print_jobs set printed_at = now() where id = $1", [list.id]);
  }
}
