import { app } from "./app.js";
import { config } from "./config.js";
import { pool } from "./db.js";
import { closeStreams } from "./lib/streams.js";

const LONGEST_WAIT_MS = 20_000;

const server = app.listen(config.PORT, () => {
  console.info(`listening on ${config.PORT}`);
});

/** A new version is on its way: finish what has begun, then go. */
function stop() {
  const late = setTimeout(() => process.exit(1), LONGEST_WAIT_MS);
  closeStreams();
  server.close(async () => {
    await pool.end();
    clearTimeout(late);
    process.exit(0);
  });
}

process.on("SIGTERM", stop);
process.on("SIGINT", stop);
