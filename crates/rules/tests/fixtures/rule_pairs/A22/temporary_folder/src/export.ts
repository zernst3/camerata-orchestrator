import { writeFile } from "node:fs/promises";
import { join } from "node:path";

export async function writeReport(folder: string, lines: string[]) {
  const file = join(folder, "report.csv");
  await writeFile(file, `${lines.join("\n")}\n`, "utf8");
  return file;
}
