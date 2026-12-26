import type { Knex } from "knex";

export async function up(knex: Knex): Promise<void> {
  await knex.schema.createTable("cakes", (table) => {
    table.uuid("id").primary().defaultTo(knex.fn.uuid());
    table.text("name").notNullable().unique();
    table.text("filling");
    table.integer("price_cents").notNullable().checkPositive();
    table.boolean("on_offer").notNullable().defaultTo(true);
  });

  await knex.schema.createTable("orders", (table) => {
    table.uuid("id").primary().defaultTo(knex.fn.uuid());
    table.uuid("cake_id").notNullable().references("id").inTable("cakes");
    table.text("customer_name").notNullable();
    table.text("customer_phone").notNullable();
    table.text("inscription");
    table.date("collect_on").notNullable().index();
    table.integer("price_cents").notNullable().checkPositive();
    table.timestamp("ordered_at", { useTz: true }).notNullable().defaultTo(knex.fn.now());
    table.timestamp("collected_at", { useTz: true });
  });
}

export async function down(knex: Knex): Promise<void> {
  await knex.schema.dropTable("orders");
  await knex.schema.dropTable("cakes");
}
