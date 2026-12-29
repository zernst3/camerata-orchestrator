use camerata_api_types::app_database::Claimed;

use super::*;

const MAIN: &str = "datasource db {\n  provider = \"postgresql\"\n}\n";
const MIGRATION: (&str, &str) = ("prisma/migrations/1_a/migration.sql", "select 1;");

fn read_all(files: &[(&str, &str)]) -> RepoDatabase {
    let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    Prisma.read(&files.collect::<Vec<_>>())
}

/// `orders.no required`, each claim in the order of the file.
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

fn of(models: &str) -> Vec<String> {
    let text = format!("{MAIN}{models}");
    claims(&read_all(&[MIGRATION, ("prisma/schema.prisma", &text)]))
}

#[test]
fn a_field_claims_its_column_under_the_name_in_the_database() {
    let found = of("enum State {\n OPEN\n}\nmodel Order {\n  id String @id @default(cuid()) // the key\n  dueDate DateTime? @map(\"due_date\")\n  state State @default(OPEN)\n  tags String[]\n  find Unsupported(\"tsvector\")?\n  @@map(\"orders\")\n  @@index([dueDate])\n}\n");
    assert_eq!(
        found,
        [
            "orders.id",
            "orders.id required",
            "orders.due_date",
            "orders.state",
            "orders.state required",
            "orders.tags",
            "orders.find",
        ]
    );
}

#[test]
fn a_rule_of_the_field_or_of_the_model_is_a_claim() {
    let found = of("model User {\n  email String? @unique(map: \"one\")\n  phone String?\n  name String?\n  team String?\n  @@unique([phone(sort: Desc)])\n  @@unique([name, team])\n  @@unique([team], where: raw(\"active\"))\n  @@schema(\"auth\")\n}\n");
    assert_eq!(
        found,
        [
            "auth.User.email",
            "auth.User.email unique",
            "auth.User.phone",
            "auth.User.phone unique",
            "auth.User.name",
            "auth.User.team",
        ]
    );
}

const PAIR: &str = "model Order {\n  id String @id\n  userId String? @map(\"user_id\")\n  user User? @relation(\n    fields: [userId],\n    references: [id])\n}\nmodel User {\n  id String @id\n  orders Order[]\n  @@map(\"users\")\n}\n";

#[test]
fn a_relation_claims_a_key_unless_the_client_keeps_it() {
    assert!(of(PAIR).contains(&"Order.user_id -> users".to_string()));
    assert!(!of(PAIR).iter().any(|c| c.contains("orders")));
    let own = MAIN.replace('}', "  relationMode = \"prisma\"\n}");
    let text = format!("{own}{PAIR}");
    let found = read_all(&[MIGRATION, ("prisma/schema.prisma", &text)]);
    assert!(!claims(&found).iter().any(|c| c.contains("->")));
}

#[test]
fn many_files_are_one_model() {
    let found = read_all(&[
        MIGRATION,
        ("prisma/schema/main.prisma", MAIN),
        ("prisma/schema/a.prisma", "model A {\n  id Int @id\n  b B? @relation(fields: [bId], references: [id])\n  bId Int?\n}\n"),
        ("prisma/schema/b.prisma", "model B {\n  id Int @id\n  a A[]\n}\n"),
    ]);
    assert!(claims(&found).contains(&"A.bId -> B".to_string()));
    assert!(found.claims.iter().all(|c| c.model == "prisma/"));
}

#[test]
fn without_migrations_the_model_is_the_schema() {
    let text = format!("{MAIN}{PAIR}");
    let found = read_all(&[("prisma/schema.prisma", &text)]);
    assert!(found.claims.is_empty());
    let [schema] = found.schemas.as_slice() else {
        panic!("one schema");
    };
    let names: Vec<String> = schema.tables.iter().map(|t| t.name.to_string()).collect();
    assert_eq!(names, ["Order", "users"]);
    assert!(schema.tables.iter().all(|t| t.made));
}

#[test]
fn two_schemas_beside_one_folder_are_said() {
    let text = format!("{MAIN}{PAIR}");
    let found = read_all(&[
        MIGRATION,
        ("prisma/schema.prisma", &text),
        ("prisma/schema.local.prisma", &text),
    ]);
    assert!(found.claims.is_empty());
    assert!(found.queries_not_read[0].reason.contains("more than one"));
    let mongo = text.replace("postgresql", "mongodb");
    let found = read_all(&[MIGRATION, ("prisma/schema.prisma", &mongo)]);
    assert!(found.claims.is_empty() && found.queries_not_read.is_empty());
}
