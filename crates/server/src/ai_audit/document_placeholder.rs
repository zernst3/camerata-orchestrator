//! A placeholder in a document: `HARBOUR_API_KEY=your_harbour_api_key` in a README leaks nothing.

use std::sync::LazyLock;

use regex::Regex;

use super::*;

/// One line that gives a name a value and holds nothing else.
static ONE_SETTING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r#"^(?:[-*] )?`?(?:export )?(?P<name>[A-Z][A-Z0-9_]*) ?[=:] ?["']?(?P<value>[a-z][a-z_-]*)["']?`?$"#,
    )
    .ok()
});

/// How a value starts that tells the reader to put his own in its place. `changeme` and `example` are
/// not among them: people leave such a value in, and then it is the real one.
const TELLS_TO_REPLACE: &[&str] = &["replace-with-your-", "insert-your-", "your-"];

/// Ends of a name whose value somebody else hands out, so a placeholder can't work in its place.
const HANDED_OUT: &[&str] = &[
    "_API_KEY",
    "_ACCESS_KEY",
    "_ACCESS_TOKEN",
    "_API_TOKEN",
    "_CLIENT_ID",
    "_CLIENT_SECRET",
];

/// Parts of a name whose value the owner of the app makes up. Whatever stands there works.
const MADE_UP: &[&str] = &[
    "ADMIN", "ROOT", "MASTER", "PASS", "PWD", "JWT", "SIGN", "SESSION", "COOKIE", "ENCRYPT",
    "SALT", "INTERNAL", "AUTH", "CRON", "WEBHOOK",
];

/// The longest line that the check quotes whole.
const WHOLE_LINE: usize = 160;

/// Whether the row says nothing but that a document gives a key a placeholder. All of this has to
/// hold, and every other row keeps its severity:
///
/// - the file is a document, which no app loads;
/// - the row has the words of the check itself. The text of a reviewer may speak of more than the
///   line it quotes;
/// - it quotes one whole line, and that line gives one name one value;
/// - the name is that of a key that somebody else hands out;
/// - the value tells the reader to put his own there and holds no word that isn't in the name, so
///   nothing can hide in it.
pub(super) fn is_placeholder_in_a_document(f: &Finding) -> bool {
    use crate::onboard::{audit::title_for, files};
    let line = f.snippet.trim();
    let is_of_the_check = f.detail == title_for(&f.rule_id) && f.also_locations.is_empty();
    if files::text_kind(&f.path) != Some(files::TextKind::Docs)
        || !is_of_the_check
        || f.snippet.chars().count() >= WHOLE_LINE
    {
        return false;
    }
    let Some(setting) = ONE_SETTING.as_ref().and_then(|p| p.captures(line)) else {
        return false;
    };
    let (name, value) = (&setting["name"], setting["value"].replace('_', "-"));
    let own = TELLS_TO_REPLACE
        .iter()
        .find_map(|start| value.strip_prefix(start));
    let is_in_the_name = |word: &str| {
        let mut words = name.split('_');
        word == "here" || words.any(|part| part.eq_ignore_ascii_case(word))
    };
    HANDED_OUT.iter().any(|end| name.ends_with(end))
        && !MADE_UP.iter().any(|part| name.contains(part))
        && own.is_some_and(|own| own.split('-').all(is_in_the_name))
}
