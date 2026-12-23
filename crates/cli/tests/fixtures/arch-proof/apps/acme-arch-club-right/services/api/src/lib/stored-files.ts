import { readFile } from "node:fs/promises";
import path from "node:path";
import { config } from "../config.js";
import { Refusal } from "./refusal.js";

const HANDOUTS = path.join(config.FILES_DIR, "handouts");

/** The content of a handout that the office has put on the club's disk. */
export async function readHandout(name: string): Promise<Buffer> {
  const file = path.resolve(HANDOUTS, name);
  if (!file.startsWith(HANDOUTS + path.sep)) throw new Refusal(404, "This handout does not exist.");
  try {
    return await readFile(file);
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") {
      throw new Refusal(404, "This handout does not exist.");
    }
    throw err;
  }
}
