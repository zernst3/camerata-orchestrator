import pg from "pg";
import { config } from "../config.js";
import { waitingFigures } from "../lib/waiting-figures.js";

const client = new pg.Client({ connectionString: config.DATABASE_URL });

/** Hears every new line of the log as the database writes it. */
export async function listen(): Promise<void> {
  client.on("error", (err) => {
    console.error("the connection to the log is gone", err);
    process.kill(process.pid, "SIGTERM");
  });
  client.on("notification", (note) => {
    waitingFigures.push({ action: note.payload ?? "", at: new Date().toISOString() });
  });
  await client.connect();
  await client.query("listen audit_line");
}

export async function stopListening(): Promise<void> {
  await client.end();
}
