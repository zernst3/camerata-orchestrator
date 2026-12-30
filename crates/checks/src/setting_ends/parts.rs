//! Names of settings that code puts together while it runs: only a part of them stands in a file.

use std::collections::BTreeSet;

/// Names that are put together while the code runs show only a part: `"MAIL_" + key`,
/// `f"{service}_API_KEY"`.
#[derive(Default)]
pub(super) struct Parts<'t> {
    starts: BTreeSet<&'t str>,
    ends: BTreeSet<&'t str>,
    /// Code writes a name in capitals and asks for that setting: `os.environ[key.upper()]`.
    pub(super) any: bool,
    /// It puts the parts of a name together out of words that stand in several places.
    pub(super) of_words: bool,
}

impl<'t> Parts<'t> {
    pub(super) fn read(&mut self, text: &'t str) {
        self.any |= text.lines().any(|line| {
            CAPITALS.iter().any(|sign| line.contains(sign))
                && READS
                    .iter()
                    .flat_map(|sign| line.match_indices(sign).map(|(i, s)| (i, i + s.len())))
                    .filter(|(start, end)| is_near_capitals(line, *start, *end))
                    .any(|(_, end)| !shows_a_part(&line[end..]))
        });
        // Spring puts the parts of a name together out of a class.
        self.of_words |=
            text.contains("@ConfigurationProperties") || text.contains("@ConfigMapping");
        // A class of settings says all its names: `env_prefix="SHOP_"` stands before each field.
        let has_class = text.contains("BaseSettings");
        let is_of_class = |before: &str| {
            let before = before.trim_end_matches(['"', '\'', ' ']);
            let before = before.trim_end_matches(['=', ':', '"', '\'', ' ']);
            has_class && before.ends_with("env_prefix")
        };
        let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
        let mut from = 0;
        while let Some(start) = text[from..].find(is_part).map(|i| from + i) {
            let end = text[start..].find(|c| !is_part(c));
            let end = end.map_or(text.len(), |i| start + i);
            let word = &text[start..end];
            let (before, after) = (&text[..start], &text[end..]);
            if word.len() >= 4 {
                if word.ends_with('_') && !is_of_class(before) && goes_on(before, after) {
                    self.starts.insert(word);
                }
                if word.starts_with('_') && before.ends_with('}') {
                    self.ends.insert(word);
                }
            }
            from = end;
        }
    }

    /// What the code has to put beside each part to ask for `name`, as [`plain`] writes it.
    pub(super) fn beside(&self, name: &str) -> Vec<String> {
        let starts = self
            .starts
            .iter()
            .filter_map(|part| name.strip_prefix(part));
        let ends = self.ends.iter().filter_map(|part| name.strip_suffix(part));
        let whole = self.any.then_some(name);
        starts.chain(ends).chain(whole).map(plain).collect()
    }
}

/// What writes a word in capitals.
const CAPITALS: [&str; 4] = [".toUpperCase(", ".upper()", ".upcase", "ToUpper("];
/// What reads a setting.
const READS: [&str; 5] = ["env[", "environ", "getenv", "ENV[", "env.get("];

/// How far a read and the capitals may stand apart. In a built file everything stands in one line.
const NEAR: usize = 200;

/// Whether the read at `start` is one, and no start of a longer word such as "environment", with
/// something beside it that writes capitals.
fn is_near_capitals(line: &str, start: usize, end: usize) -> bool {
    let is_word = line[..end].ends_with("environ")
        && line[end..].starts_with(|c: char| c.is_ascii_alphabetic());
    let from = line.floor_char_boundary(start.saturating_sub(NEAR));
    let to = line.ceil_char_boundary((end + NEAR).min(line.len()));
    !is_word && CAPITALS.iter().any(|sign| line[from..to].contains(sign))
}

/// Whether a read shows the name it asks for, or a part that [`Parts::read`] finds. `after` is what
/// stands behind `getenv`: only the value is in capitals in `os.getenv("LEVEL").upper()`.
fn shows_a_part(after: &str) -> bool {
    let calls = [".get(", ".pop(", ".setdefault(", "(", "["];
    let argument = calls.iter().find_map(|call| after.strip_prefix(call));
    let argument = argument.unwrap_or(after).trim_start();
    let is_put_together = argument.starts_with(['f', '`']);
    let argument = argument.strip_prefix('f').unwrap_or(argument);
    let Some(quote) = argument.chars().next().filter(|c| "\"'`".contains(*c)) else {
        return false;
    };
    let Some((name, rest)) = argument[1..].split_once(quote) else {
        return false;
    };
    if !is_put_together {
        return !rest.trim_start().starts_with(['+', '%', '.']);
    }
    // `f"SHOP_{key.upper()}"` and `f"{key.upper()}_KEY"` show a part.
    let is_long = |part: &str| {
        let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
        part.len() >= 4 && part.chars().all(is_part)
    };
    let start = name.split(['{', '$']).next().unwrap_or_default();
    let end = name.rsplit('}').next().unwrap_or_default();
    (is_long(start) && start.ends_with('_')) || (is_long(end) && end.starts_with('_'))
}

/// `db_port`, `db-port`, `dbPort` and `DB_PORT` are one.
pub(super) fn plain(word: &str) -> String {
    let word = word.chars().filter(char::is_ascii_alphanumeric);
    word.map(|c| c.to_ascii_lowercase()).collect()
}

/// Whether something is put behind a word that ends with `_`: `"MAIL_" + key`, `f"MAIL_{key}"`,
/// `"MAIL_%s"`, `key.startswith("MAIL_")`, `prefix="MAIL_"`. A list of such words puts nothing
/// together.
fn goes_on(before: &str, after: &str) -> bool {
    let Some(rest) = after.strip_prefix(['"', '\'', '`']) else {
        return after.starts_with(['{', '$', '%', '*']);
    };
    let before = before.trim_end_matches(['"', '\'', '`', 'f', ' ']);
    // It is taken away.
    if ["replace(", "removeprefix(", "split("]
        .iter()
        .any(|call| before.ends_with(call))
    {
        return false;
    }
    let is_named = [":", "=", "(", ".."]
        .iter()
        .any(|sign| before.ends_with(sign));
    let is_joined = rest.trim_start().starts_with(['+', '.']);
    is_joined
        || (is_named && !rest.trim_start().starts_with(','))
        || before.ends_with("startswith(")
        || before.ends_with("prefixed(")
}
