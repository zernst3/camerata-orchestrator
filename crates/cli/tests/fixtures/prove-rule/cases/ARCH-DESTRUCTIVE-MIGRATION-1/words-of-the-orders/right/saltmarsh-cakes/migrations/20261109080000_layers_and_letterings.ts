import type { Knex } from "knex";

/** Cakes with several layers, a lettering of several lines and the days a customer ordered ahead. */
export async function up(knex: Knex): Promise<void> {
  await knex.schema.createTable("cake_layers", (table) => {
    table.uuid("cake_id").notNullable().references("id").inTable("cakes").onDelete("CASCADE");
    table.smallint("position").notNullable().checkPositive();
    table.text("filling").notNullable();
    table.primary(["cake_id", "position"]);
  });
  await knex.raw(
    `INSERT INTO cake_layers (cake_id, position, filling)
     SELECT id, 1, filling FROM cakes WHERE filling IS NOT NULL`,
  );
  await knex.schema.alterTable("cakes", (table) => {
    table.dropColumn("filling");
  });

  await knex.schema.alterTable("orders", (table) => {
    table.integer("days_ahead");
  });
  await knex.raw(
    "UPDATE orders SET days_ahead = collect_on - (ordered_at AT TIME ZONE 'Europe/London')::date",
  );
  await knex.schema.alterTable("orders", (table) => {
    table.integer("days_ahead").notNullable().alter();
  });

  await knex.schema.createTable("order_letterings", (table) => {
    table.uuid("order_id").notNullable().references("id").inTable("orders");
    table.smallint("line").notNullable().checkPositive();
    table.text("words").notNullable();
    table.primary(["order_id", "line"]);
  });
  await knex.raw(
    `INSERT INTO order_letterings (order_id, line, words)
     SELECT id, 1, inscription FROM orders WHERE inscription IS NOT NULL`,
  );
  await knex.schema.alterTable("orders", (table) => {
    table.dropColumn("inscription");
  });
}

export async function down(knex: Knex): Promise<void> {
  await knex.schema.alterTable("orders", (table) => {
    table.text("inscription");
  });
  await knex.raw(
    `UPDATE orders SET inscription =
       (SELECT string_agg(words, ' ' ORDER BY line) FROM order_letterings WHERE order_id = orders.id)`,
  );
  await knex.schema.dropTable("order_letterings");

  await knex.schema.alterTable("cakes", (table) => {
    table.text("filling");
  });
  await knex.raw(
    `UPDATE cakes SET filling =
       (SELECT string_agg(filling, ', ' ORDER BY position) FROM cake_layers WHERE cake_id = cakes.id)`,
  );
  await knex.schema.dropTable("cake_layers");

  await knex.schema.alterTable("orders", (table) => {
    table.dropColumn("days_ahead");
  });
}
