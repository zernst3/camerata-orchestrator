//! Columns whose default, reference or name looks like a type, and changes of a column in every
//! way a tool writes them.

use super::*;

#[tokio::test]
async fn a_default_is_no_type() {
    let sql = |what, own: &str| {
        let text = format!("create table orders (\n  id bigint primary key,\n  {own}\n);\n");
        column(what, (START, 3, own), &[(START, &text)])
    };
    let of = |what, path: &str, code: &str, line: usize, quote: &str| {
        column(what, (path, line, quote), &[(path, code)])
    };
    let prisma = "model orders {
  id BigInt @id
  order_number String @default(uuid())
}
";
    let django = "class Order(models.Model):
    order_number = models.CharField(default=uuid.uuid4, max_length=36)
";
    let alchemy = "class Order(Base):
    __tablename__ = 'orders'
    order_number = Column(String, default=lambda: str(uuid.uuid4()))
";
    let mapped = "class Order(Base):
    __tablename__ = 'orders'
    order_number: Mapped[str] = mapped_column(default=uuid.uuid4)
";
    let drizzle = "export const orders = pgTable('orders', {
  order_number: text('order_number').$defaultFn(() => uuid()),
});
";
    stay_open(vec![
        of(
            "Prisma",
            "db/schema.prisma",
            prisma,
            3,
            "order_number String @default(uuid())",
        ),
        of(
            "Django",
            "db/models.py",
            django,
            2,
            "order_number = models.CharField(default=uuid.uuid4, max_length=36)",
        ),
        of(
            "SQLAlchemy",
            "db/models.py",
            alchemy,
            3,
            "order_number = Column(String, default=lambda: str(uuid.uuid4()))",
        ),
        of(
            "SQLAlchemy, mapped",
            "db/models.py",
            mapped,
            3,
            "order_number: Mapped[str] = mapped_column(default=uuid.uuid4)",
        ),
        of(
            "Drizzle",
            "db/schema.ts",
            drizzle,
            2,
            "order_number: text('order_number').$defaultFn(() => uuid())",
        ),
        sql("MySQL", "order_number varchar(36) default (uuid())"),
        sql("a date", "order_number text default (now()::date)"),
        sql(
            "a reference",
            "order_number text references numbers (value)",
        ),
        sql(
            "made by the database",
            "order_number text generated always as (id::int) stored",
        ),
        sql(
            "a cast in the default",
            "order_number text not null default gen_random_uuid()::text",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_later_change_in_any_spelling() {
    let table =
        "create table orders (\n  id bigint primary key,\n  order_number uuid not null\n);\n";
    let of = |what, path: &str, later: &str| {
        let quote = (START, 3, "order_number uuid not null");
        column(what, quote, &[(START, table), (path, later)])
    };
    let sql = |what, later| of(what, "db/migrations/2_later.sql", later);
    stay_open(vec![
        sql(
            "in quotes, as dump tools write it",
            "alter table \"public\".\"orders\" alter column \"order_number\" type text;",
        ),
        sql(
            "in brackets",
            "ALTER TABLE [dbo].[orders] ALTER COLUMN [order_number] nvarchar(max);",
        ),
        sql(
            "without the word type",
            "alter table orders alter column order_number nvarchar(max);",
        ),
        sql(
            "with spaces around the dot",
            "alter table public . orders alter column order_number set data type text;",
        ),
        sql(
            "dropped in quotes",
            "drop table \"public\".\"orders\";\ncreate table \"public\".\"orders\" (order_number text);",
        ),
        of(
            "in XML",
            "db/changelog/2.xml",
            "<changeSet id=\"2\">\n  <modifyDataType tableName=\"orders\" \
             columnName=\"order_number\" newDataType=\"text\"/>\n</changeSet>\n",
        ),
        of(
            "in YAML",
            "db/changelog/2.yaml",
            "- modifyDataType:\n    tableName: orders\n    columnName: order_number\n    \
             newDataType: text\n",
        ),
        of(
            "in a folder of patches",
            "db/patches/2.ts",
            "export const up = (db) =>\n  db.alterTable('orders').alterColumn('order_number', \
             'text');\n",
        ),
        of(
            "in a script anywhere",
            "tools/fix.js",
            "knex.schema.alterTable('orders', (t) => t.text('order_number').alter());\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_column_that_takes_any_text() {
    let table =
        |column: &str| format!("create table orders (\n  id bigint primary key,\n  {column}\n);\n");
    let sql = |what, own: &str| {
        let text = table(own);
        column(what, (START, 3, own), &[(START, &text)])
    };
    let mut named = sql("a type as its name", "uuid text not null");
    named.files[0].1 = READS.replace("order_number", "uuid");
    let drizzle = "export const orders = pgTable('orders', {
  id: bigint('id'),
  order_number: text('order_number', { enum: ['a', 'b'] }),
});
";
    let prisma = "model orders {
  id BigInt @id
  order_number String
}

model parcels {
  order_number String @db.Uuid
}
";
    let any = table("order_number text not null");
    stay_open(vec![
        sql("not empty", "order_number text check (order_number <> '')"),
        sql(
            "not too long",
            "order_number text check (char_length(order_number) < 200)",
        ),
        named,
        column(
            "a list only the code knows",
            (
                "src/schema.ts",
                3,
                "text('order_number', { enum: ['a', 'b'] })",
            ),
            &[("src/schema.ts", drizzle)],
        ),
        column(
            "another column",
            (START, 2, "id bigint primary key"),
            &[(START, &any)],
        ),
        column(
            "another model",
            ("db/schema.prisma", 7, "order_number String @db.Uuid"),
            &[("db/schema.prisma", prisma)],
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_later_change_of_the_column() {
    let uuid =
        "create table orders (\n  id bigint primary key,\n  order_number uuid not null\n);\n";
    let of = |what, path: &str, later: &str| {
        let quote = (START, 3, "order_number uuid not null");
        column(what, quote, &[(START, uuid), (path, later)])
    };
    let sql = |what, later| of(what, "db/migrations/2_later.sql", later);
    stay_open(vec![
        sql(
            "two changes on one line",
            "alter table orders alter column id type int, alter column order_number type text;",
        ),
        sql(
            "a line break in the statement",
            "alter\n  table\n  orders\n  alter column order_number type text;",
        ),
        sql(
            "two spaces",
            "alter  table  orders alter column order_number type text;",
        ),
        sql(
            "dropped and made again",
            "drop table orders;\ncreate table orders (order_number text);",
        ),
        sql(
            "a new table under the old name",
            "create table orders_new (order_number text);\nalter table orders_new rename to orders;",
        ),
        of(
            "in Python",
            "db/migrations/2_later.py",
            "def up():\n    op.alter_column('orders', 'order_number', type_=sa.Text())\n",
        ),
        of(
            "in JavaScript",
            "db/migrations/2_later.js",
            "exports.up = (k) => k.schema.alterTable('orders', (t) => \
             t.text('order_number').alter());\n",
        ),
    ])
    .await;
}
