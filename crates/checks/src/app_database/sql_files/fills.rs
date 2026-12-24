//! What a function that runs before a new row is written does to a column of the row, and the
//! triggers that a script makes on tables it names while it runs.

use crate::supabase::sql_quotes::strip_sql_comments;

/// What a function does to one column of a new row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fills {
    No,
    /// The function gives the row on to code that is not read, or names the column in another way.
    MayFill,
    Yes,
}

/// A function, read for what it does to a new row.
pub(super) struct Filling {
    words: Vec<String>,
    /// Whether the row as a whole may come from somewhere else.
    any: bool,
}

impl Filling {
    pub(super) fn read(text: &str) -> Self {
        let text = strip_sql_comments(text).to_lowercase();
        let body = body(&text);
        let words = words(body.unwrap_or_default());
        let any = body.is_none() || !text.contains("plpgsql") || gives_another_row(&words);
        Filling { words, any }
    }

    pub(super) fn of(&self, column: &str) -> Fills {
        let column = column.to_lowercase();
        let word = |at: usize| self.words.get(at).map_or("", String::as_str);
        let mut found = if self.any { Fills::MayFill } else { Fills::No };
        for at in 0..self.words.len() {
            if word(at) != column {
                // A text may hold the name: `format('... %I', 'owner_id')`.
                let is_text = word(at).starts_with('\'');
                if is_text && crate::app_database::words(word(at)).contains(&column) {
                    found = found.max(Fills::MayFill);
                }
                continue;
            }
            let of = |row: &str| at >= 2 && word(at - 1) == "." && word(at - 2) == row;
            let is_checked = of("old") || (of("new") && word(at + 1) != "[");
            let is_filled = of("new")
                && match word(at + 1) {
                    ":=" => true,
                    "=" => at < 3 || starts_a_statement(word(at - 3)),
                    _ => is_into(&self.words[..at - 2]),
                };
            if is_filled {
                return Fills::Yes;
            }
            if !is_checked {
                found = found.max(Fills::MayFill);
            }
        }
        found
    }
}

/// The text between the dollar quotes of a function.
fn body(text: &str) -> Option<&str> {
    let start = text.find('$')?;
    let mark = start + 1 + text[start + 1..].find('$')?;
    let quote = &text[start..=mark];
    let inside = &text[mark + 1..];
    Some(&inside[..inside.find(quote)?])
}

/// The names, texts and signs of a body. A text in quotes is one of them, and so is `:=`.
fn words(body: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut left = body;
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    while let Some(first) = left.chars().next() {
        let length = first.len_utf8();
        let end = match first {
            '\'' | '"' => left[1..].find(first).map_or(left.len(), |at| at + 2),
            c if is_name(c) => left.find(|c| !is_name(c)).unwrap_or(left.len()),
            ':' if left.starts_with(":=") => 2,
            _ => length,
        };
        if first == '"' {
            all.push(left[..end].trim_matches('"').to_string());
        } else if !first.is_whitespace() {
            all.push(left[..end].to_string());
        }
        left = &left[end..];
    }
    all
}

fn starts_a_statement(before: &str) -> bool {
    matches!(before, ";" | "begin" | "then" | "else" | "loop")
}

/// Whether a value goes `into` what follows `before`: `select id, now() into new.a, new.b`. Only
/// names with commas between them stand there.
fn is_into(before: &[String]) -> bool {
    let Some(into) = before.iter().rposition(|w| w == "into") else {
        return false;
    };
    let list = before[into + 1..].iter().map(String::as_str);
    let list: Vec<&str> = list.filter(|w| *w != "strict").collect();
    let is_name = |w: &str| w.chars().all(|c| c.is_alphanumeric() || c == '_');
    let fits = |w: &&str| is_name(w) || matches!(*w, "." | ",");
    let goes_on = |two: &[&str]| !(is_name(two[0]) && is_name(two[1]));
    list.iter().all(fits)
        && list.windows(2).all(goes_on)
        && list.last().is_none_or(|last| *last == ",")
}

/// Whether the function writes the row as a whole, or gives back another one.
fn gives_another_row(words: &[String]) -> bool {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    (0..words.len()).any(|at| match word(at) {
        "return" => {
            let is_a_row = matches!(word(at + 1), "new" | "old" | "null");
            !(is_a_row && matches!(word(at + 2), ";" | "")) && word(at + 1) != ";"
        }
        "new" => match word(at + 1) {
            ":=" => true,
            "=" => at == 0 || starts_a_statement(word(at - 1)),
            "." => false,
            _ => at > 0 && matches!(word(at - 1), "into" | "strict"),
        },
        _ => false,
    })
}

/// The functions of the triggers that `code` makes while it runs and that act before a new row is
/// written. `None` for one whose name is put together too.
pub(super) fn triggers_in(code: &str) -> Vec<Option<String>> {
    let code = strip_sql_comments(code).to_lowercase();
    let code: Vec<&str> = code.split_whitespace().collect();
    let code = code.join(" ");
    let mut found = Vec::new();
    for (at, _) in code.match_indices("trigger ") {
        let before = code[..at].trim_end();
        if !(before.ends_with("create") || before.ends_with("replace")) {
            continue;
        }
        let made = &code[at..];
        let runs = ["execute function ", "execute procedure "];
        let runs = runs.iter().filter_map(|w| Some((made.find(w)?, w.len())));
        let Some((until, length)) = runs.min() else {
            // How it goes on is put together somewhere else.
            found.push(None);
            continue;
        };
        if !acts_on_new_rows(&made[..until]) {
            continue;
        }
        let name = made[until + length..].split('(').next().unwrap_or_default();
        let name = name.rsplit('.').next().unwrap_or_default().trim();
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '"');
        let is_shown = !name.is_empty() && name.chars().all(is_name);
        found.push(is_shown.then(|| name.trim_matches('"').to_string()));
    }
    found
}

/// Whether a trigger acts before a new row is written, as far as its text shows when it acts.
fn acts_on_new_rows(made: &str) -> bool {
    let is_sign = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '%'));
    let words: Vec<&str> = made.split(is_sign).filter(|w| !w.is_empty()).collect();
    let Some(from) = words.iter().position(|w| *w == "before") else {
        return !words.iter().any(|w| matches!(*w, "after" | "instead"));
    };
    let events = words[from..].iter().take_while(|w| **w != "on");
    let events: Vec<&str> = events.skip(1).copied().collect();
    let only_others = events.iter().any(|w| matches!(*w, "update" | "delete"))
        && !events.iter().any(|w| *w == "insert" || w.contains('%'));
    !only_others
}
