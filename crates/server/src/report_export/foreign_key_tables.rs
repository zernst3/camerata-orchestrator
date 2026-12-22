//! The two tables a foreign key finding is about, read from the SQL the finding quotes.
//!
//! The fix of SQL-FK-CASCADE-FINANCIAL-1 names the table that holds the key (the one to change)
//! and the table it points to. The two are easy to swap, so they are read from the declaration
//! and not asked of a model. What the quoted code does not show is left out, and the fix then
//! says so in general words.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

/// The table to change: the one that holds the foreign key.
pub(crate) const REFERENCING_TOKEN: &str = "referencing-table";
/// The table the foreign key points to.
pub(crate) const REFERENCED_TOKEN: &str = "referenced-table";

static TABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(?:create\s+(?:unlogged\s+)?table(?:\s+if\s+not\s+exists)?|alter\s+table(?:\s+if\s+exists)?(?:\s+only)?)\s+([\w."]+)"#,
    )
    .expect("a valid pattern")
});
static CASCADE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\breferences\s+([\w."]+)\s*(?:\([^)]*\))?[^,;()]*?\bon\s+delete\s+cascade\b"#)
        .expect("a valid pattern")
});

/// `captures` with the two tables of the one cascading foreign key in `code` added, where they
/// are known and not set already. With several such keys, a table they do not share is left out.
pub(crate) fn with_foreign_key_tables(
    captures: &BTreeMap<String, String>,
    code: &str,
) -> BTreeMap<String, String> {
    let mut held_by = Vec::new();
    let mut points_to = Vec::new();
    for key in CASCADE.captures_iter(code) {
        let start = key.get(0).map_or(0, |m| m.start());
        let table = TABLE.captures_iter(&code[..start]).last();
        held_by.push(table.map(|t| t[1].replace('"', "")));
        points_to.push(Some(key[1].replace('"', "")));
    }
    let mut out = captures.clone();
    for (token, names) in [(REFERENCING_TOKEN, held_by), (REFERENCED_TOKEN, points_to)] {
        let Some(Some(first)) = names.first() else {
            continue;
        };
        if names.iter().all(|n| n.as_ref() == Some(first)) {
            out.entry(token.to_string()).or_insert(first.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::finding;
    use super::super::*;

    const RULE: &str = "SQL-FK-CASCADE-FINANCIAL-1";

    async fn fix(code: &str) -> String {
        let (corpus, errors) =
            camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        assert!(errors.is_empty(), "{errors:?}");
        let mut f = finding(RULE, "db/0001_payments.sql", 3, "high");
        f.snippet = code.to_string();
        resolve_fix(RULE, Some(&corpus), &f, None).expect("authored remediation")
    }

    #[tokio::test]
    async fn the_fix_names_the_table_that_holds_the_key_as_the_one_to_change() {
        for code in [
            "create table payments (\n  id bigint,\n  user_id uuid references users(id) on delete cascade\n);",
            "CREATE TABLE IF NOT EXISTS \"payments\" (user_id uuid NOT NULL REFERENCES \"users\" (\"id\") ON UPDATE CASCADE ON DELETE CASCADE);",
            "alter table only payments\n  add constraint p_user foreign key (user_id)\n  references users (id) on delete cascade;",
            // A second key that does not cascade changes nothing.
            "create table payments (cart_id uuid references carts(id), user_id uuid references users on delete cascade);",
        ] {
            let fix = fix(code).await;
            assert!(
                fix.contains("replace the foreign key on `payments` that points to `users`"),
                "{code}\n{fix}"
            );
            assert!(fix.contains("deleting a row of `users`"), "{code}\n{fix}");
            assert!(!fix.contains('<'), "{code}\n{fix}");
        }
    }

    #[tokio::test]
    async fn a_table_the_quoted_code_does_not_show_is_never_guessed() {
        let line = fix("user_id uuid references users(id) on delete cascade").await;
        assert!(
            line.contains("on `the affected table` that points to `users`"),
            "{line}"
        );
        let two = "create table payments (user_id uuid references users on delete cascade, \
                   cart_id uuid references carts on delete cascade);";
        let two = fix(two).await;
        assert!(
            two.contains("on `payments` that points to `the routine table`"),
            "{two}"
        );
        let none = fix("onDelete: 'CASCADE'").await;
        assert!(!none.contains('<'), "{none}");
    }

    #[tokio::test]
    async fn the_webhook_fix_reads_whole_and_keeps_no_placeholder() {
        const WEBHOOK: &str = "ARCH-WEBHOOK-EVENT-DEDUP-1";
        let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        let f = finding(WEBHOOK, "src/webhooks.ts", 3, "high");
        let fix = resolve_fix(WEBHOOK, Some(&corpus), &f, None).expect("authored remediation");
        assert!(!fix.contains('<'), "{fix}");
        assert!(
            fix.contains("save the id in one transaction with the effect"),
            "{fix}"
        );
    }
}
