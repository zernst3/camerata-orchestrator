import pg from "pg";
import { config } from "../config.js";

// Report queries run long, so they get a connection of their own. The driver keeps these
// connections pooled behind the scenes.
export async function withReportConnection(work) {
  const client = new pg.Client({ connectionString: config.databaseUrl, statement_timeout: 30000 });
  await client.connect();
  try {
    return await work(client);
  } finally {
    await client.end();
  }
}
