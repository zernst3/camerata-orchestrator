//! The columns in the text of `.or("status.eq.new,and(total.gt.5,note.is.null)")`. A value may be
//! put in while the app runs (`` `name.ilike.%${term}%` ``), a name may not.

use crate::client_server::text::Piece;

/// Stands for what the code puts in.
const HOLE: char = '\u{1}';

/// How deep `and(...)` and `or(...)` may stand in each other.
const MOST_DEEP: usize = 20;

/// The columns that the filter names, `None` for a part whose column the code does not show.
pub(super) fn columns(pieces: &[Piece<'_>]) -> Vec<Option<String>> {
    let text: String = pieces
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.clone(),
            _ => HOLE.to_string(),
        })
        .collect();
    let mut found = Vec::new();
    of(&text, MOST_DEEP, &mut found);
    found
}

fn of(text: &str, deep: usize, found: &mut Vec<Option<String>>) {
    for part in parts(text) {
        let part = part.trim();
        let bare = part.strip_prefix("not.").unwrap_or(part);
        let inside = ["and(", "or("]
            .iter()
            .find_map(|word| bare.strip_prefix(word)?.strip_suffix(')'));
        match (inside, deep.checked_sub(1)) {
            (Some(inside), Some(deep)) => of(inside, deep, found),
            (Some(_), None) => found.push(None),
            (None, _) => found.push(column(bare)),
        }
    }
}

/// `status` of `status.eq.new`.
fn column(part: &str) -> Option<String> {
    const OPERATORS: &[&str] = &[
        "eq",
        "neq",
        "gt",
        "gte",
        "lt",
        "lte",
        "like",
        "ilike",
        "match",
        "imatch",
        "is",
        "isdistinct",
        "in",
        "cs",
        "cd",
        "ov",
        "sl",
        "sr",
        "nxr",
        "nxl",
        "adj",
        "fts",
        "plfts",
        "phfts",
        "wfts",
        "not",
    ];
    let mut at = 0;
    for word in part.split('.') {
        let operator = word.split('(').next().unwrap_or(word);
        if at > 0 && OPERATORS.contains(&operator) {
            let column = &part[..at - 1];
            return (!column.contains(HOLE)).then(|| column.to_string());
        }
        at += word.len() + 1;
    }
    None
}

/// The parts between the commas that stand in no brackets and no quotes.
fn parts(text: &str) -> Vec<&str> {
    let (mut all, mut from) = (Vec::new(), 0);
    let (mut open, mut in_quotes, mut is_escaped) = (0usize, false, false);
    for (at, c) in text.char_indices() {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => in_quotes = !in_quotes,
            _ if in_quotes => {}
            '(' | '{' => open += 1,
            ')' | '}' => open = open.saturating_sub(1),
            ',' if open == 0 => {
                all.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    all.push(&text[from..]);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<Option<String>> {
        columns(&[Piece::Text(text.to_string())])
    }

    fn named(names: &[&str]) -> Vec<Option<String>> {
        names.iter().map(|n| Some(n.to_string())).collect()
    }

    #[test]
    fn every_column_of_a_filter_is_found() {
        assert_eq!(
            read("a.eq.INSERT,and(b.eq.x,not.or(c.not.cd.{d,e},f.in.(1,2))),g.is.null"),
            named(&["a", "b", "c", "f", "g"])
        );
        assert_eq!(read("a.eq.\"x,y.eq.z\",not.b.gt.1"), named(&["a", "b"]));
        assert_eq!(read("meta->>tier.eq.gold"), named(&["meta->>tier"]));
    }

    #[test]
    fn a_value_may_be_put_in_and_a_name_may_not() {
        let text = |t: &str| Piece::Text(t.to_string());
        let found = columns(&[
            text("a.ilike.%"),
            Piece::Open,
            text("%,b.in.("),
            Piece::Open,
            text(")"),
        ]);
        assert_eq!(found, named(&["a", "b"]));
        assert_eq!(columns(&[Piece::Open]), [None]);
        assert_eq!(columns(&[Piece::Open, text(".eq.1")]), [None]);
        assert_eq!(read("strange"), [None]);
    }
}
