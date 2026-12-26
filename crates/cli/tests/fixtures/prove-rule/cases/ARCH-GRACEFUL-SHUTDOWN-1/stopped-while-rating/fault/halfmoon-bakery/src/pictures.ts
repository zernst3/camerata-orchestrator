import { setTimeout as sleep } from "node:timers/promises";

import pg from "pg";
import sharp from "sharp";
import { z } from "zod";

const settings = z.object({ DATABASE_URL: z.string().min(1) }).parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 2 });
pool.on("error", (error) => console.error("database connection lost:", error.name));

/** Makes the small picture for the shop from the next photo that the bakers have sent. */
async function nextPicture(): Promise<boolean> {
  const found = await pool.query<{ loaf_id: string; photo: Buffer }>(
    `SELECT loaf_id, photo FROM pictures
      WHERE small IS NULL AND refused_at IS NULL ORDER BY sent_at LIMIT 1`,
  );
  const picture = found.rows[0];
  if (!picture) {
    return false;
  }
  let small: Buffer;
  try {
    small = await sharp(picture.photo, { limitInputPixels: 50_000_000 })
      .rotate()
      .resize({ width: 480, height: 360, fit: "cover" })
      .webp({ quality: 78 })
      .toBuffer();
  } catch (error) {
    console.error("photo not usable:", picture.loaf_id, (error as Error).name);
    await pool.query("UPDATE pictures SET refused_at = now() WHERE loaf_id = $1", [
      picture.loaf_id,
    ]);
    return true;
  }
  await pool.query("UPDATE pictures SET small = $2 WHERE loaf_id = $1", [picture.loaf_id, small]);
  return true;
}

const stop = new AbortController();

process.once("SIGTERM", () => {
  console.log("stopping after this picture");
  stop.abort();
  setTimeout(() => process.exit(1), 20_000).unref();
});

while (!stop.signal.aborted) {
  const made = await nextPicture().catch((error: Error) => {
    console.error("no picture made:", error.name);
    return false;
  });
  if (!made) {
    await sleep(5_000, undefined, { signal: stop.signal }).catch(() => undefined);
  }
}

await pool.end();
process.exit(0);
