//! `if not exists (select 1 from orders limit 1) then alter table orders ...`: a change for a table
//! without rows. The files are read as they run on a new database, and there the table is empty.

use crate::supabase::do_block::DoBlock;

/// Whether all that the block does is a change to a table that it finds empty before.
pub(super) fn changes_an_empty_table(block: &DoBlock) -> bool {
    let [only] = block.statements.as_slice() else {
        return false;
    };
    let line = |text: &str| -> String {
        let words: Vec<&str> = text.split_whitespace().collect();
        words
            .join(" ")
            .to_lowercase()
            .replace("( ", "(")
            .replace(" )", ")")
    };
    let (body, change) = (line(&block.body), line(&only.text));
    let read = || {
        let rest = body.strip_prefix("begin if not exists (select ")?;
        let (what, rest) = rest.split_once(" from ")?;
        let (table, rest) = rest.split_once(") then ")?;
        let table = table.strip_suffix(" limit 1").unwrap_or(table);
        let rest = rest.strip_prefix(change.trim_end_matches(';'))?;
        let table = table.strip_prefix("only ").unwrap_or(table);
        let words = change.strip_prefix("alter table ")?;
        let words = words.strip_prefix("if exists ").unwrap_or(words);
        let words = words.strip_prefix("only ").unwrap_or(words);
        let is_it = words.split(' ').next() == Some(table);
        let is_all = matches!(
            rest.trim_start_matches(';').trim(),
            "end if; end" | "end if; end;"
        );
        Some(matches!(what, "1" | "*" | "true") && is_it && is_all)
    };
    read().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_one(body: &str) -> bool {
        let block = DoBlock::read(&format!("do $$ {body} $$")).expect("a block");
        changes_an_empty_table(&block)
    }

    #[test]
    fn a_change_to_an_empty_table_is_one() {
        assert!(is_one(
            "begin if not exists (select 1 from shop.orders limit 1) then
               alter table shop.orders alter column no set not null; end if; end"
        ));
    }

    #[test]
    fn another_table_or_another_question_is_none() {
        let change = "alter table orders alter column no set not null;";
        for body in [
            format!("begin if not exists (select 1 from other) then {change} end if; end"),
            format!("begin if exists (select 1 from orders) then {change} end if; end"),
            format!(
                "begin if not exists (select 1 from orders where a = 1) then {change} end if; end"
            ),
            format!(
                "begin if not exists (select 1 from orders) then {change} else null; end if; end"
            ),
            format!("begin {change} end"),
        ] {
            assert!(!is_one(&body), "{body}");
        }
    }
}
