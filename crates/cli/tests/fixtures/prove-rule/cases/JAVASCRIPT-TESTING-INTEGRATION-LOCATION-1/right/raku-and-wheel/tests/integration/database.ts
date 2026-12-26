import { PostgreSqlContainer } from "@testcontainers/postgresql";
import pg from "pg";
import { test } from "vitest";

import { PgWaitlist, tables, type Waitlist } from "../../src/workshops.js";

/** A test with a Postgres of its own, which holds the studio's two workshops. */
export const itWithDatabase = test.extend<{ pool: pg.Pool; waitlist: Waitlist }>({
  pool: async ({}, use) => {
    const container = await new PostgreSqlContainer("postgres:18-alpine").start();
    const pool = new pg.Pool({ connectionString: container.getConnectionUri() });
    try {
      await pool.query(tables);
      await pool.query(
        "INSERT INTO workshops (id, seats) VALUES ('raku-evening', 6), ('glaze-basics', 4)",
      );
      await use(pool);
    } finally {
      await pool.end();
      await container.stop();
    }
  },
  waitlist: async ({ pool }, use) => use(new PgWaitlist(pool)),
});
