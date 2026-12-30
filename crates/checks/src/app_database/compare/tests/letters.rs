//! SQL in the code for a database that keeps the letters of a name without quotes.

use super::*;

const MODEL: &str = "model Link {\n  id Int @id\n  lastClicked DateTime?\n  key String\n  domain String\n}\nmodel Domain {\n  id Int @id\n}\n";

fn asked(provider: &str, sql: &str) -> Comparison {
    let schema = format!("datasource db {{\n  provider = \"{provider}\"\n}}\n{MODEL}");
    let client = match provider {
        "mysql" => "import { connect } from '@planetscale/database';\nconst conn = connect({});",
        "sqlite" => {
            "import { createClient } from '@libsql/client';\nconst conn = createClient({});"
        }
        _ => "import { Client } from 'pg';\nconst conn = new Client();",
    };
    let code = format!("{client}\nexport const a = () => conn.query(\"{sql}\");");
    let files = [
        ("prisma/schema.prisma".to_string(), schema),
        ("src/a.ts".to_string(), code),
    ];
    compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]))
}

#[test]
fn a_table_without_quotes_keeps_its_letters() {
    let right = asked("mysql", "update Link set lastClicked = ? where id = ?");
    assert!(differences(&right).is_empty());
    assert!(right.not_compared.is_empty(), "{:?}", right.not_compared);
    assert_eq!(right.compared, 1);
    // A column fits in any letters.
    let small = asked("mysql", "update Link set lastclicked = ? where id = ?");
    assert!(differences(&small).is_empty());
    assert!(small.not_compared.is_empty());
    // A table and a column may differ only in their letters.
    let both = asked(
        "mysql",
        "select l.id from Link l join Domain d on d.id = l.domain",
    );
    assert!(differences(&both).is_empty());
    assert!(both.not_compared.is_empty());
    let wrong = asked("mysql", "update Link set lastSeen = ? where id = ?");
    assert_eq!(differences(&wrong), ["column Link.lastseen (never made)"]);
}

#[test]
fn a_table_in_other_letters_is_open_for_mysql_and_right_for_sqlite() {
    let found = asked("mysql", "select id from link");
    assert!(differences(&found).is_empty());
    assert_eq!(found.not_compared.len(), 1);
    assert!(found.not_compared[0].reason.contains("other letters"));
    let found = asked("sqlite", "select id from link order by lastClicked");
    assert!(differences(&found).is_empty());
    assert!(found.not_compared.is_empty());
}

#[test]
fn postgres_reads_the_name_in_small_letters() {
    let found = asked("postgresql", "select id from Link");
    assert_eq!(differences(&found), ["table link (never made)"]);
}
