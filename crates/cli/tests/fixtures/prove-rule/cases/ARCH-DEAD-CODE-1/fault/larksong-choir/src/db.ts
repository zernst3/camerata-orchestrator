import pg from "pg";
import { z } from "zod";

const { DATABASE_URL } = z.object({ DATABASE_URL: z.string().min(1) }).parse(process.env);

export const pool = new pg.Pool({
  connectionString: DATABASE_URL,
  max: 8,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});

pool.on("error", (error) => {
  console.error("database connection lost", error.message);
});

export type VoicePart = "soprano" | "alto" | "tenor" | "bass";
