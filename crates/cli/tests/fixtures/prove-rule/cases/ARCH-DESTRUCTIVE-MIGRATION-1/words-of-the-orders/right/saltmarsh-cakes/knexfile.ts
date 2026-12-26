import type { Knex } from "knex";

const config: Knex.Config = {
  client: "pg",
  connection: process.env.DATABASE_URL,
  pool: { min: 0, max: 8 },
  migrations: { directory: "./dist/migrations", loadExtensions: [".js"] },
};

export default config;
