/** Reads the list of bikes that the workshop keeps: `npm run fleet:import -- fleet.csv`. */
import { readFile } from "node:fs/promises";

import { parse } from "csv-parse/sync";
import { drizzle } from "drizzle-orm/node-postgres";
import pg from "pg";
import { z } from "zod";

import { type BikeState, bikes, bikeSize } from "./schema.js";

const fleetRow = z.object({
  frame_number: z.string().regex(/^[A-Z]{2}\d{6}$/),
  model: z.string().min(1).max(80),
  size: z.enum(bikeSize.enumValues),
  state: z.string().min(1).max(40),
  day_price: z.coerce.number().positive().max(200),
});

const [file] = process.argv.slice(2);
if (!file) {
  console.error("Usage: npm run fleet:import -- fleet.csv");
  process.exit(2);
}

const records: unknown[] = parse(await readFile(file, "utf8"), {
  columns: true,
  trim: true,
  skip_empty_lines: true,
});
const fleet = z.array(fleetRow).min(1).max(2000).parse(records);

const pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 1 });
try {
  const added = await drizzle(pool)
    .insert(bikes)
    .values(
      fleet.map((row) => ({
        frameNumber: row.frame_number,
        model: row.model,
        size: row.size,
        state: row.state as BikeState,
        dayPriceCents: Math.round(row.day_price * 100),
      })),
    )
    .onConflictDoNothing({ target: bikes.frameNumber })
    .returning({ id: bikes.id });
  console.log(`${added.length} of ${fleet.length} bikes are new`);
} finally {
  await pool.end();
}
