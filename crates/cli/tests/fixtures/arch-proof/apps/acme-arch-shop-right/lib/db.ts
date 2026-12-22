import { Pool } from "pg";
import { env } from "@/lib/env";

const globalForDb = globalThis as unknown as { pgPool?: Pool };

// One small pool per server instance, reused across requests.
export const pool =
  globalForDb.pgPool ??
  new Pool({ connectionString: env.DATABASE_URL, max: 3, idleTimeoutMillis: 10_000 });

globalForDb.pgPool = pool;
