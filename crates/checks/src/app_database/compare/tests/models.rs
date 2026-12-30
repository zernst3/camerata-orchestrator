//! What a model claims against what the migrations make.

use super::*;

const MADE: &str = "CREATE TABLE \"users\" (\"id\" TEXT NOT NULL, \"email\" TEXT, CONSTRAINT \"users_pkey\" PRIMARY KEY (\"id\"));
CREATE TABLE \"orders\" (\"id\" TEXT NOT NULL, \"no\" INTEGER, \"user_id\" TEXT, CONSTRAINT \"orders_pkey\" PRIMARY KEY (\"id\"));
CREATE TABLE \"tags\" (\"id\" TEXT NOT NULL, CONSTRAINT \"tags_pkey\" PRIMARY KEY (\"id\"));";

const MODEL: &str = "datasource db {
  provider = \"postgresql\"
}
model User {
  id String @id
  email String?
  orders Order[]
  @@map(\"users\")
}
model Order {
  id String @id
  no Int?
  userId String? @map(\"user_id\")
  @@map(\"orders\")
}
model Tag {
  id String @id
  @@map(\"tags\")
}
";

/// The model with one change against these migrations.
fn asked(change: (&str, &str), later: &[&str]) -> Comparison {
    assert!(MODEL.contains(change.0), "{}", change.0);
    let model = MODEL.replacen(change.0, change.1, 1);
    with_files(&model, later, &[])
}

fn with_files(model: &str, later: &[&str], more: &[(&str, &str)]) -> Comparison {
    let steps = [&[MADE], later].concat();
    let steps = steps.iter().enumerate();
    let mut files: Vec<(String, String)> = steps
        .map(|(i, text)| {
            let path = format!("prisma/migrations/{:04}_step/migration.sql", i + 1);
            (path, text.to_string())
        })
        .collect();
    files.push(("prisma/schema.prisma".to_string(), model.to_string()));
    files.extend(more.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]))
}

const DUE: (&str, &str) = (
    "  no Int?\n",
    "  no Int?\n  dueOn DateTime? @map(\"due_on\")\n",
);

#[test]
fn a_model_that_the_migrations_follow_is_correct() {
    let found = asked(("", ""), &[]);
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
    assert_eq!(found.models, 3);
}

#[test]
fn a_field_without_a_column_is_a_difference_at_the_line_of_the_field() {
    let found = asked(DUE, &[]);
    assert_eq!(differences(&found), ["column orders.due_on (never made)"]);
    let one = &found.differences[0];
    assert!(one.by_model);
    assert_eq!(
        (one.place.path.as_str(), one.place.line),
        ("prisma/schema.prisma", 13)
    );
    let made = asked(DUE, &["alter table orders add column due_on timestamp;"]);
    assert!(differences(&made).is_empty() && made.not_compared.is_empty());
    let dropped = asked(
        ("", ""),
        &["alter table orders rename column no to number;"],
    );
    assert_eq!(
        differences(&dropped),
        ["column orders.no (renamed to number)"]
    );
}

#[test]
fn a_rule_that_only_the_model_has() {
    let unique = ("  no Int?\n", "  no Int? @unique\n");
    let found = asked(unique, &[]);
    assert_eq!(
        differences(&found),
        ["column orders.no (only the model says unique)"]
    );
    let index = "create unique index orders_no_key on orders (no);";
    assert!(differences(&asked(unique, &[index])).is_empty());
    let gone = asked(unique, &[index, "drop index orders_no_key;"]);
    assert_eq!(differences(&gone).len(), 1);

    let required = ("  no Int?\n", "  no Int\n");
    let found = asked(required, &[]);
    assert_eq!(
        differences(&found),
        ["column orders.no (only the model says required)"]
    );
    let set = "alter table orders alter column no set not null;";
    assert!(differences(&asked(required, &[set])).is_empty());
    let block = asked(required, &[&format!("do $$ begin {set} end $$;")]);
    assert!(differences(&block).is_empty());
    assert!(reason(&block, "orders.no").contains("may not have run"));
}

#[test]
fn a_key_that_only_the_model_has() {
    let relation = (
        "  userId String? @map(\"user_id\")\n",
        "  userId String? @map(\"user_id\")\n  user User? @relation(fields: [userId], references: [id])\n",
    );
    let found = asked(relation, &[]);
    assert_eq!(
        differences(&found),
        ["column orders.user_id (only the model leads to users)"]
    );
    let key = "alter table orders add constraint a foreign key (user_id) references users (id);";
    assert!(differences(&asked(relation, &[key])).is_empty());
    let dropped = asked(relation, &[key, "alter table orders drop constraint a;"]);
    // It is said and left open: see `models_in_part.rs`.
    assert!(differences(&dropped).is_empty());
    assert_eq!(reason(&dropped, "orders.user_id"), reasons::KEY_REMOVED);
}

#[test]
fn a_database_that_is_stricter_than_the_model_is_correct() {
    let stricter = "alter table orders alter column no set not null;
        create unique index a on orders (no); alter table orders add column more text;";
    let found = asked(("", ""), &[stricter]);
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
}

const ONE_MORE: &str = "model Refund {\n  id String @id\n  note String?\n  @@map(\"refunds\")\n}\n";

#[test]
fn one_table_that_no_migration_makes_is_a_difference_and_several_are_not_compared() {
    let one = format!("{MODEL}{ONE_MORE}");
    let found = with_files(&one, &[], &[]);
    assert_eq!(differences(&found), ["table refunds (never made)"]);
    let two = format!("{one}{}", ONE_MORE.replace("efund", "eturn"));
    let two = two.replacen(DUE.0, DUE.1, 1);
    let found = with_files(&two, &[], &[]);
    assert_eq!(differences(&found), ["column orders.due_on (never made)"]);
    for name in ["refunds", "returns"] {
        assert_eq!(reason(&found, name), reasons::NOT_DESCRIBED);
    }
}

#[test]
fn migrations_of_something_else_say_nothing_of_the_model() {
    let files = |sql: &str| {
        vec![
            ("supabase/migrations/1_a.sql".to_string(), sql.to_string()),
            ("prisma/schema.prisma".to_string(), MODEL.to_string()),
        ]
    };
    let of = |sql: &str| {
        let read = read(&files(sql), &readers());
        compare(&BTreeMap::from([("shop".to_string(), read)]))
    };
    let other = of("create table logs (id int);");
    assert!(other.differences.is_empty() && other.not_compared.is_empty());
    assert_eq!(other.models, 0);
    let few = of("create table users (id text);");
    assert!(few.differences.is_empty());
    assert!(few.not_compared[0].reason.contains("most of the tables"));
}

#[test]
fn a_migration_in_code_may_make_what_no_sql_file_makes() {
    let step = "export const up = (pgm) => { pgm.addColumn('orders', { due_on: 'date' }); };";
    let model = MODEL.replacen(DUE.0, DUE.1, 1);
    let found = with_files(&model, &[], &[("migrations/2_b.js", step)]);
    assert!(differences(&found).is_empty());
    assert!(reason(&found, "orders.due_on").contains("migration in code"));
}

#[test]
fn a_name_that_only_a_model_has_is_no_wrong_query() {
    let model = MODEL.replacen(DUE.0, DUE.1, 1);
    let code = format!("{CLIENT}supabase.from('orders').select('due_on, colour');");
    let found = with_files(&model, &[], &[("src/a.ts", &code)]);
    let all = [
        "column orders.colour (never made)",
        "column orders.due_on (never made)",
    ];
    assert_eq!(differences(&found), all);
    assert_eq!(found.differences.iter().filter(|d| d.by_model).count(), 1);
    assert!(reason(&found, "orders.due_on").contains("a model names it"));
}

#[test]
fn a_rule_that_a_block_puts_together_is_not_certain() {
    let unique = ("  no Int?\n", "  no Int? @unique\n");
    let block = |code: &str| format!("do $$ begin execute format('{code}', 'a'); end $$;");
    let any = block("alter table orders add constraint %I unique (%I)");
    let found = asked(unique, &[&any]);
    assert!(differences(&found).is_empty());
    assert!(reason(&found, "orders.no").contains("the rule may be there"));
    let rename = block("alter table orders rename constraint x to %I");
    assert_eq!(differences(&asked(unique, &[&rename])).len(), 1);
}

#[test]
fn a_copy_of_a_table_has_its_columns() {
    let copy = |with: &str| {
        format!(
            "create table orders_new (like orders {with}); drop table orders;
             alter table orders_new rename to orders;"
        )
    };
    let found = asked(DUE, &[&copy("")]);
    assert_eq!(differences(&found), ["column orders.due_on (never made)"]);
    assert!(found.not_compared.is_empty());
    let unique = ("  no Int?\n", "  no Int? @unique\n");
    let index = "create unique index orders_no_key on orders (no);";
    let lost = asked(unique, &[index, &copy("including defaults")]);
    assert_eq!(differences(&lost).len(), 1);
    let kept = asked(unique, &[index, &copy("including all")]);
    assert!(differences(&kept).is_empty());
}

#[test]
fn what_one_statement_leaves_open_is_said_once_for_a_table() {
    let block = "do $$ begin alter table orders alter column no set not null;
        alter table orders alter column user_id set not null; end $$;";
    let model =
        MODEL
            .replacen("  no Int?", "  no Int", 1)
            .replacen("userId String?", "userId String", 1);
    let found = with_files(&model, &[block], &[]);
    assert!(differences(&found).is_empty());
    assert_eq!(found.not_compared.len(), 1);
    assert!(reason(&found, "orders.no, user_id").contains("may not have run"));
}

#[test]
fn an_escape_sign_leaves_the_file_clear() {
    let update = "update orders set no = 1 where user_id like 'A\\_%' escape '\\';";
    let found = asked(DUE, &[update]);
    assert_eq!(differences(&found), ["column orders.due_on (never made)"]);
}

/// A model of another table says nothing about this one, and `UserNote` is not `usernote`.
#[test]
fn a_name_counts_only_in_the_model_of_its_own_table() {
    let model = "datasource db {\n provider = \"postgresql\"\n url = env(\"DATABASE_URL\")\n}
model UserNote {\n id Int @id\n text String\n}\nmodel Shop {\n id Int @id\n color String\n}\n";
    let made = "create table \"UserNote\" (id int primary key, text text not null);
create table \"Shop\" (id int primary key, color text not null);";
    let with = |sql: &str| {
        let code = format!(
            "import {{ Pool }} from 'pg';
const pool = new Pool({{ connectionString: process.env.DATABASE_URL }});
pool.query(`{sql}`);"
        );
        let files = [
            ("prisma/schema.prisma", model),
            ("prisma/migrations/20240101000000_a/migration.sql", made),
            ("src/a.ts", code.as_str()),
        ];
        let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
        compare(&BTreeMap::from([(
            "shop".to_string(),
            read(&files, &readers()),
        )]))
    };
    let column = with("update \"UserNote\" set \"color\" = 1");
    assert_eq!(differences(&column), ["column UserNote.color (never made)"]);
    let letters = with("select text from UserNote");
    assert_eq!(letters.differences.len(), 1, "{:?}", letters.not_compared);
    assert_eq!(with("select text from \"UserNote\"").differences, []);
}
