use camerata_api_types::app_database::Claimed;

use super::*;

const MIGRATION: (&str, &str) = ("drizzle/0000_a.sql", "select 1;");
const PG: &str = "import { pgTable, text, integer, uuid, unique, uniqueIndex, foreignKey, index, pgSchema, pgTableCreator, customType, pgEnum } from 'drizzle-orm/pg-core';\n";

fn read_all(files: &[(&str, &str)]) -> RepoDatabase {
    let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    Drizzle.read(&files.collect::<Vec<_>>())
}

fn claims(found: &RepoDatabase) -> Vec<String> {
    let said = |c: &camerata_api_types::app_database::Claim| {
        let says = match &c.says {
            Claimed::Exists => String::new(),
            Claimed::Required => " required".to_string(),
            Claimed::Unique => " unique".to_string(),
            Claimed::ForeignKey(to) => format!(" -> {to}"),
        };
        format!("{}.{}{says}", c.table, c.column)
    };
    found.claims.iter().map(said).collect()
}

fn of(code: &str) -> Vec<String> {
    let text = format!("{PG}{code}");
    claims(&read_all(&[MIGRATION, ("src/schema.ts", &text)]))
}

#[test]
fn a_column_has_the_name_that_its_type_gets() {
    let found = of("export const orders = pgTable('orders', {
        id: uuid('id').defaultRandom().primaryKey(),
        dueDate: text('due_date', { length: 3 }).notNull().unique(),
        note: text(),
        userId: integer('user_id').references(() => users.id, { onDelete: 'cascade' }),
      });
      export const users = pgTable('users', (t) => ({ id: t.integer().primaryKey() }));");
    assert_eq!(
        found,
        [
            "orders.id",
            "orders.id required",
            "orders.due_date",
            "orders.due_date required",
            "orders.due_date unique",
            "orders.note",
            "orders.user_id",
            "orders.user_id -> users",
            "users.id",
            "users.id required",
        ]
    );
}

#[test]
fn a_rule_beside_the_columns_is_a_claim_when_it_is_about_one() {
    let found = of("export const users = pgTable('users', { id: text('id') });
      export const orders = pgTable('orders', {
        a: text('a_name'), b: text('b'), c: text('c'), d: text('d'),
      }, (t) => [
        uniqueIndex('x').on(t.a), unique().on(t.b, t.c), index('y').on(t.c),
        foreignKey({ columns: [t.d], foreignColumns: [users.id] }),
      ]);");
    assert_eq!(
        found,
        [
            "users.id",
            "orders.a_name",
            "orders.a_name unique",
            "orders.b",
            "orders.c",
            "orders.d",
            "orders.d -> users",
        ]
    );
}

#[test]
fn schemas_creators_shared_columns_and_own_types_are_followed() {
    let shared = "import { text } from 'drizzle-orm/pg-core';
      export const times = { madeAt: text('made_at').notNull() };
      export const key = () => text('id').primaryKey();";
    let schema = format!(
        "{PG}import {{ times, key }} from './shared';
      const shop = pgSchema('shop');
      const state = pgEnum('state', ['a']);
      const money = customType({{ dataType: () => 'money' }});
      const make = pgTableCreator((name) => `app_${{name}}`);
      export const a = shop.table('orders', {{ id: key(), ...times }});
      export const b = make('users', {{ state: state('state').notNull(), sum: money('sum') }});"
    );
    let found = read_all(&[
        MIGRATION,
        ("src/schema.ts", &schema),
        ("src/shared.ts", shared),
    ]);
    let mut all = claims(&found);
    all.sort();
    assert_eq!(
        all,
        [
            "app_users.state",
            "app_users.state required",
            "app_users.sum",
            "shop.orders.id",
            "shop.orders.id required",
            "shop.orders.made_at",
            "shop.orders.made_at required",
        ]
    );
    assert!(found.queries_not_read.is_empty());
}

#[test]
fn columns_that_the_code_does_not_show_are_said() {
    let code = format!("{PG}import {{ more }} from '@acme/columns';\nexport const a = pgTable('a', {{ id: text('id'), ...more }});");
    let found = read_all(&[MIGRATION, ("src/schema.ts", &code)]);
    assert_eq!(claims(&found), ["a.id"]);
    assert!(found.queries_not_read[0].reason.contains("read in part"));
}

#[test]
fn a_config_with_snake_case_names_the_columns() {
    let code = format!("{PG}export const a = pgTable('a', {{ dueDate: text(), b: text('bB') }});");
    let config =
        "export default defineConfig({ casing: 'snake_case', schema: './src/schema.ts' });";
    let found = read_all(&[
        MIGRATION,
        ("src/schema.ts", &code),
        ("drizzle.config.ts", config),
    ]);
    assert_eq!(claims(&found), ["a.due_date", "a.bB"]);
}

#[test]
fn without_migrations_the_model_is_the_schema() {
    let code = format!("{PG}export const a = pgTable('a', {{ id: text('id') }});");
    let found = read_all(&[("src/schema.ts", &code)]);
    assert!(found.claims.is_empty());
    assert_eq!(found.schemas[0].tables[0].name, Name::public("a"));
}
