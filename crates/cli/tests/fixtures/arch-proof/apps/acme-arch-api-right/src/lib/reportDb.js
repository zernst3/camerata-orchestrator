import pg from "pg";
import { config } from "../config.js";

// Report queries run long, so they get a small pool of their own and never hold up the
// connections the rest of the API uses.
const reportPool = new pg.Pool({
  connectionString: config.databaseUrl,
  max: 3,
  statement_timeout: 30000,
});
reportPool.on("error", (error) => console.error("report connection lost", error));

export function closeReportPool() {
  return reportPool.end();
}

export async function withReportConnection(work) {
  const client = await reportPool.connect();
  try {
    return await work(client);
  } finally {
    client.release();
  }
}
