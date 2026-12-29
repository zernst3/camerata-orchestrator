import { rm } from "node:fs/promises";
import { join } from "node:path";

export const storage = {
  remove: (path: string) => rm(join(process.env.FILES_DIR!, path)),
};
