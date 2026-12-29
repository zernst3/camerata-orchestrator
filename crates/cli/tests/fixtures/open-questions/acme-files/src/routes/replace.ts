import { inngest } from "../client";
import { db } from "../db";

export async function replaceFile(id: string, next: string) {
  const row = await db.files.find(id);
  await db.files.replace(id, next);
  await inngest.send({ name: "file/replaced", data: { path: row.oldPath } });
}
