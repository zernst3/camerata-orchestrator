import { beforeEach } from "vitest";
import { db } from "../src/db";

// `npm test` starts a database of its own on this machine.
const url = new URL(process.env.DATABASE_URL ?? "postgres://localhost:54329/test");
if (url.hostname !== "localhost") throw new Error("The tests only run against a local database.");

beforeEach(async () => {
  await db.query("truncate orders, carts restart identity cascade");
});
