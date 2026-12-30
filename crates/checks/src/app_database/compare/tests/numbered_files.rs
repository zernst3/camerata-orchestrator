//! A folder of numbered files that code of the app runs, under another name than `migrations`.

use super::*;

const RUN: &str = "const dir = path.join(__dirname, 'sql');
for (const f of fs.readdirSync(dir).filter((f) => f.endsWith('.sql')).sort()) {
  await pool.query(fs.readFileSync(path.join(dir, f), 'utf8'));
}";
const ASK: &str = "import { Pool } from 'pg';
const pool = new Pool({ connectionString: process.env.DATABASE_URL });
pool.query('select total from orders'); pool.query('select label from orders');";

fn with(names: [&str; 3], (runs_at, run): (&str, &str)) -> Comparison {
    let made = [
        "create table orders (id int primary key, total int, old_name text);",
        "alter table orders drop column total;",
        "alter table orders rename column old_name to label;",
    ];
    let mut files: Vec<(String, String)> = names
        .iter()
        .zip(made)
        .map(|(name, text)| (format!("db/sql/{name}"), text.to_string()))
        .collect();
    files.push(("src/a.ts".to_string(), ASK.to_string()));
    files.push((runs_at.to_string(), run.to_string()));
    compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]))
}

#[test]
fn the_files_ran_in_their_order_when_code_runs_the_folder() {
    let found = with(
        ["001-init.sql", "010-drop.sql", "042-name.sql"],
        ("src/migrate.ts", RUN),
    );
    let gone = differences(&found);
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert!(gone[0].starts_with("column orders.total"), "{gone:?}");
    assert_eq!(found.not_compared, []);
}

#[test]
fn without_a_sign_of_the_order_the_later_files_may_not_have_run() {
    let plain = ["001-init.sql", "010-drop.sql", "042-name.sql"];
    let one_file = "fs.readFileSync('db/sql/001-init.sql')";
    for (names, run) in [
        (plain, ("src/migrate.ts", "export const x = 1;")),
        (plain, ("src/migrate.ts", one_file)),
        (plain, ("tests/setup.test.ts", RUN)),
        (
            ["001-init.sql", "001-drop.sql", "042-name.sql"],
            ("src/migrate.ts", RUN),
        ),
        (
            ["001-init.sql", "drop.sql", "042-name.sql"],
            ("src/migrate.ts", RUN),
        ),
    ] {
        let found = with(names, run);
        assert_eq!(found.differences, [], "{names:?} {run:?}");
        assert!(!found.not_compared.is_empty(), "{names:?} {run:?}");
    }
}
