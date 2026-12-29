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
}

impl<'t> Parts<'t> {
    pub(super) fn read(&mut self, text: &'t str) {
        let capitals = [".toUpperCase(", ".upper()", ".upcase", "ToUpper("];
        self.any |= text.lines().any(|line| {
            capitals.iter().any(|sign| line.contains(sign))
                && ["env[", "environ", "getenv", "ENV[", "env.get("]
                    .iter()
                    .any(|e| line.contains(e))
        });
        // Spring puts the parts of a name together out of a class.
        self.any |= text.contains("@ConfigurationProperties") || text.contains("@ConfigMapping");
        let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
        let mut from = 0;
        while let Some(start) = text[from..].find(is_part).map(|i| from + i) {
            let end = text[start..].find(|c| !is_part(c));
            let end = end.map_or(text.len(), |i| start + i);
            let word = &text[start..end];
            let (before, after) = (&text[..start], &text[end..]);
            if word.len() >= 4 {
                if word.ends_with('_') && goes_on(before, after) {
                    self.starts.insert(word);
                }
                if word.starts_with('_') && before.ends_with('}') {
                    self.ends.insert(word);
                }
            }
            from = end;
        }
    }

    pub(super) fn may_be(&self, name: &str) -> bool {
        self.starts.iter().any(|part| name.starts_with(part))
            || self.ends.iter().any(|part| name.ends_with(part))
    }
}

/// Whether something is put behind a word that ends with `_`: `"MAIL_" + key`, `f"MAIL_{key}"`,
/// `"MAIL_%s"`, `key.startswith("MAIL_")`, `prefix="MAIL_"`. A list of such words puts nothing
/// together.
fn goes_on(before: &str, after: &str) -> bool {
    let Some(rest) = after.strip_prefix(['"', '\'', '`']) else {
        return after.starts_with(['{', '$', '%', '*']);
    };
    let before = before.trim_end_matches(['"', '\'', '`', 'f', ' ']);
    let is_named = [":", "=", "(", ".."]
        .iter()
        .any(|sign| before.ends_with(sign));
    let is_joined = rest.trim_start().starts_with(['+', '.']);
    is_joined
        || (is_named && !rest.trim_start().starts_with(','))
        || before.ends_with("startswith(")
        || before.ends_with("prefixed(")
}
