import { readFile, readdir } from "node:fs/promises";
import pg from "pg";

const folder = new URL("./migrations/", import.meta.url);
const client = new pg.Client({ connectionString: process.env.DATABASE_URL });
await client.connect();
await client.query("create table if not exists migrations (name text primary key, ran_at timestamptz not null default now())");
const { rows } = await client.query("select name from migrations");
const done = new Set(rows.map((row) => row.name));

for (const name of (await readdir(folder)).sort()) {
  if (done.has(name)) continue;
  await client.query("begin");
  await client.query(await readFile(new URL(name, folder), "utf8"));
  await client.query("insert into migrations (name) values ($1)", [name]);
  await client.query("commit");
  console.info(`ran ${name}`);
}
await client.end();
