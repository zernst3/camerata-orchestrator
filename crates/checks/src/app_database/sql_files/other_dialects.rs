//! What SQLite and MySQL read in another way than PostgreSQL does.
//!
//! A name without quotes keeps its letters there: `ALTER TABLE lineItems` is about the table that
//! was made as `` `lineItems` ``. And SQLite asks for no comma between two rules of a table.

use std::collections::BTreeSet;

use super::File;

/// The files as PostgreSQL would have them, when they are written for one of the two. Each keeps
/// its lines.
pub(super) fn rewritten(files: &[&File]) -> Option<Vec<File>> {
    let is_other = |text: &str| {
        let mut lines = text.lines();
        lines.any(|line| {
            let line = line.trim_start().to_ascii_lowercase();
            line.starts_with("create table") && line.contains('`')
        })
    };
    if !files.iter().any(|(_, text)| is_other(text)) {
        return None;
    }
    let names: BTreeSet<&str> = files.iter().flat_map(|(_, text)| in_quotes(text)).collect();
    let one = |(path, text): &&File| (path.clone(), with_commas(&quoted(text, &names)));
    Some(files.iter().map(one).collect())
}

/// The names between backticks that hold a capital letter.
fn in_quotes(text: &str) -> impl Iterator<Item = &str> {
    let parts = text.lines().flat_map(|l| l.split('`').skip(1).step_by(2));
    parts.filter(|name| {
        name.contains(|c: char| c.is_ascii_uppercase())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn quoted(text: &str, names: &BTreeSet<&str>) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let len = match c {
            '\'' | '"' | '`' => rest[1..].find(c).map_or(rest.len(), |at| at + 2),
            '-' if rest.starts_with("--") => rest.find('\n').unwrap_or(rest.len()),
            _ if is_part(c) => rest.find(|c| !is_part(c)).unwrap_or(rest.len()),
            _ => c.len_utf8(),
        };
        let (one, after) = rest.split_at(len);
        match names.contains(one) {
            true => out.extend(["\"", one, "\""]),
            false => out.push_str(one),
        }
        rest = after;
    }
    out
}

/// A comma after a rule that another one follows on the next line.
fn with_commas(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let starts_a_rule = |line: &str| {
        let line = line.trim_start().to_ascii_lowercase();
        [
            "foreign key",
            "constraint ",
            "unique(",
            "unique (",
            "primary key",
            "check",
        ]
        .iter()
        .any(|start| line.starts_with(start))
    };
    let mut out = String::with_capacity(text.len() + 8);
    for (at, line) in lines.iter().enumerate() {
        out.push_str(line);
        let next = lines.get(at + 1).is_some_and(|next| starts_a_rule(next));
        let is_rule = starts_a_rule(line) && line.contains(')');
        if is_rule && next && !line.trim_end().ends_with([',', '(', ';']) {
            out.push(',');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Option<String> {
        let file = ("a.sql".to_string(), text.to_string());
        rewritten(&[&file]).map(|all| all[0].1.clone())
    }

    #[test]
    fn a_name_without_quotes_is_the_one_with_its_letters() {
        let made = "CREATE TABLE `lineItems` (`id` text);\n";
        let found = one(&format!(
            "{made}ALTER TABLE lineItems ADD `note` text; -- lineItems\nselect 'lineItems', id;"
        ));
        assert_eq!(
            found.unwrap(),
            format!("{made}ALTER TABLE \"lineItems\" ADD `note` text; -- lineItems\nselect 'lineItems', id;\n")
        );
        assert_eq!(one("CREATE TABLE \"lineItems\" (id int);"), None);
    }

    #[test]
    fn two_rules_need_no_comma() {
        let found = one("CREATE TABLE `a` (\n`b` int,\nFOREIGN KEY (`b`) REFERENCES `c`(`id`)\nFOREIGN KEY (`d`) REFERENCES `e`(`id`)\n);");
        assert_eq!(found.unwrap().matches("`(`id`),\nFOREIGN").count(), 1);
    }
}
