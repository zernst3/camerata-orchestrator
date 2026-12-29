//! Unique rules and keys that a statement takes away which nothing shows to have run.

use super::*;

const PRISMA: &str = "datasource db { provider = \"postgresql\" }
model users {
  id String @id
  email String @unique
}
model orders {
  id String @id
  userId String
  user users @relation(fields: [userId], references: [id])
}
";
const MADE: &str = "create table users (id text primary key, email text not null);
create table orders (id text primary key, \"userId\" text not null);
create unique index users_email_key on users (email);
alter table orders add constraint by_user foreign key (\"userId\") references users (id);";
const DROPS_INDEX: &str = "drop index users_email_key;";
const DROPS_KEY: &str = "alter table orders drop constraint by_user;";

fn in_a_block(sql: &str) -> String {
    format!("do $$ begin if current_user = 'a' then {sql} end if; end $$;")
}

fn with_model(steps: &[&str]) -> Comparison {
    let sql = format!("{MADE}\n{}", steps.join("\n"));
    let files = [
        ("prisma/migrations/20240102030405_a/migration.sql", &*sql),
        ("prisma/schema.prisma", PRISMA),
    ];
    let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
    let repo = read(&files, &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

fn is_clean(found: &Comparison) -> bool {
    differences(found).is_empty() && found.not_compared.is_empty()
}

#[test]
fn a_unique_rule_that_may_be_gone_is_said() {
    assert!(is_clean(&with_model(&[])));
    let found = with_model(&[DROPS_INDEX]);
    assert_eq!(
        differences(&found),
        ["column users.email (only the model says unique)"]
    );
    let found = with_model(&[&in_a_block(DROPS_INDEX)]);
    assert!(differences(&found).is_empty());
    assert_eq!(reason(&found, "users.email"), reasons::UNIQUE_MAY_BE_GONE);
    assert_eq!(found.not_compared.len(), 1);
    // The same for a rule of the table.
    let rule = "alter table users add constraint one_email unique (email);";
    let gone = in_a_block("alter table users drop constraint one_email;");
    let found = with_model(&[DROPS_INDEX, rule, &gone]);
    assert_eq!(reason(&found, "users.email"), reasons::UNIQUE_MAY_BE_GONE);
}

#[test]
fn a_rule_that_stays_or_comes_back_leaves_nothing_open() {
    let gone = in_a_block(DROPS_INDEX);
    let again = "create unique index users_email_key on users (email);";
    assert!(is_clean(&with_model(&[&gone, again])));
    // Another one on the same column stays, whichever comes first.
    let other = "create unique index other on users (email);";
    assert!(is_clean(&with_model(&[other, &gone])));
    assert!(is_clean(&with_model(&[
        other,
        &in_a_block("drop index other;")
    ])));
    // The block drops something else.
    assert!(is_clean(&with_model(&[&in_a_block("drop index more;")])));
    let both = "alter table orders drop constraint if exists by_user;
        alter table orders add constraint by_user foreign key (\"userId\") references users (id);";
    assert!(is_clean(&with_model(&[&in_a_block(both)])));
}

#[test]
fn a_key_that_may_be_gone_is_said() {
    let found = with_model(&[&in_a_block(DROPS_KEY)]);
    assert!(differences(&found).is_empty());
    assert_eq!(reason(&found, "orders.userId"), reasons::KEY_MAY_BE_GONE);
    // A statement that surely runs decides.
    let found = with_model(&[&in_a_block(DROPS_KEY), DROPS_KEY]);
    assert_eq!(reason(&found, "orders.userId"), reasons::KEY_REMOVED);
}

const TASKS: &str = "create table profiles (id uuid primary key, full_name text);
create table tasks (id uuid primary key, owner_id uuid constraint owner references profiles(id));";

/// A query reaches another table by the same key.
#[test]
fn a_way_by_a_key_that_may_be_gone_is_said() {
    let drop = in_a_block("alter table tasks drop constraint owner;");
    for select in [
        "id, profiles(full_name)",
        "id, profiles!owner(full_name)",
        "id, profiles!owner_id(full_name)",
    ] {
        let code = format!("supabase.from('tasks').select('{select}');");
        assert!(is_clean(&compared(&[TASKS], &code)), "{select}");
        let found = compared(&[TASKS, &drop], &code);
        assert!(differences(&found).is_empty(), "{select}");
        assert_eq!(
            reason(&found, "tasks.profiles"),
            reasons::KEY_MAY_BE_GONE,
            "{select}"
        );
    }
}
