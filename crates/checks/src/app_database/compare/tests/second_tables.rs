//! SQL in the code that has a second table only sometimes.

use super::*;

const MADE: &str = "create table events (id int primary key, session_id int, at date);
create table sessions (id int primary key, country text);";
const JOIN: &str = "${j ? 'join sessions on sessions.id = events.session_id' : ''}";

fn asked(sql: &str) -> Comparison {
    let code = format!(
        "import {{ Pool }} from 'pg';
const pool = new Pool({{ connectionString: process.env.DATABASE_URL }});
pool.query(`{sql}`);"
    );
    let files = [
        ("db/migrations/001_a.sql", MADE),
        ("src/a.ts", code.as_str()),
    ];
    let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
    compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]))
}

#[test]
fn a_name_that_only_the_second_table_has_is_open() {
    let found = asked(&format!(
        "select id ${{c ? ', country' : ''}} from events {JOIN}"
    ));
    assert_eq!(found.differences, []);
    let why: Vec<&str> = found
        .not_compared
        .iter()
        .map(|n| n.reason.as_str())
        .collect();
    assert!(why.contains(&reasons::WITH_A_JOIN), "{why:?}");
}

#[test]
fn a_name_that_no_table_has_is_a_fault_with_and_without_the_join() {
    for name in ["zz", "events.zz"] {
        let found = asked(&format!(
            "select {name} from events {JOIN} where at > now()"
        ));
        assert_eq!(
            differences(&found),
            ["column events.zz (never made)"],
            "{name}"
        );
    }
}
