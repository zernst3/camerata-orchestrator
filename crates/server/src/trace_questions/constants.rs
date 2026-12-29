//! What a name in capitals holds. It is a constant only when the code that gives it its value is found
//! and followed to something of the app, and nothing changes it or one of its fields later.

use regex::Regex;

use super::judge::Judge;
use super::made::{calls_in, given, root_of, values, As};
use super::origin::{follow, is_changed, is_loud, Ends};
use super::source::{words, Source};
use super::suppliers::runs;

/// Constants that are made of others are followed so far.
const DEEPEST: usize = 4;

impl Judge<'_> {
    /// Why a name that is written like a constant or a setting is not known to be one.
    pub(super) fn is_no_constant(&self, name: &str) -> Option<String> {
        self.no_constant(name, 0)
    }

    fn no_constant(&self, name: &str, depth: usize) -> Option<String> {
        if self.suppliers.is_moved(name) {
            return Some(format!("`{name}` gets another value later"));
        }
        if !is_loud(name) {
            return None;
        }
        if depth > DEEPEST {
            return Some(format!(
                "`{name}` is made of more names than the code follows"
            ));
        }
        let own = regex::escape(name);
        // The names of an `enum`, and what a framework reads out of the settings.
        let looks = [
            format!(r"\benum\s+(?:class\s+)?{own}\b"),
            format!(
                r"(?s)\bimport\b[^;()]{{0,2000}}\b{own}\b[^;()]{{0,2000}}\$env/(?:static|dynamic)/"
            ),
        ];
        let looks: Vec<Regex> = looks
            .iter()
            .filter_map(|look| Regex::new(look).ok())
            .collect();
        let (mut is_found, mut may_change) = (false, false);
        for (path, text) in self.code.iter().flat_map(|code| code.files.iter()) {
            if !runs(path) || !text.contains(name) {
                continue;
            }
            let source = Source::of(path, text);
            is_found |= looks.iter().any(|look| look.is_match(&source.code));
            for one in given(&source, name, &(0..source.bare.len())) {
                is_found = true;
                if !source.around(one.at).is_empty() {
                    // One that is made there is another, and is followed where it is used.
                    let left = source.statement(one.at).start.min(one.at)..one.right.start;
                    let mut left = words(&source.bare[left]);
                    if left.any(|word| matches!(word, "const" | "let" | "var" | "val" | "final")) {
                        continue;
                    }
                    return Some(format!("`{name}` gets its value in a function"));
                }
                let right = &source.code[one.right.clone()];
                let is_text = right.trim_start().starts_with(['"', '\'', '`']);
                let is_held = right.contains("as const") || right.contains("Object.freeze");
                may_change |= !is_text && !is_held && !right.contains("process.env");
                let held = calls_in(&source, &one.right).into_iter();
                let held = held.filter(|call| call.chain == "Object.freeze");
                let right = held.map(|call| call.open + 1..call.close).next();
                let right = right.unwrap_or(one.right);
                let open = follow(&source, &right, As::Value, &Ends::default()).open;
                if let Some(open) = open.first() {
                    return Some(format!(
                        "`{name}` is not known to be a constant: {}",
                        open.why
                    ));
                }
                let others = values(&source, &right, As::Value).into_iter();
                let mut others = others.map(|value| root_of(&value).to_string());
                if let Some(why) = others
                    .by_ref()
                    .filter(|other| is_loud(other) && other != name)
                    .find_map(|other| self.no_constant(&other, depth + 1))
                {
                    return Some(why);
                }
            }
        }
        // `const s = STATE; s.path = x`, `fill(STATE, body)`
        for (path, text) in self.code.iter().flat_map(|code| code.files.iter()) {
            if may_change && runs(path) && text.contains(name) {
                let source = Source::of(path, text);
                if let Some(at) = is_changed(&source, name, 0, source.bare.len()) {
                    let line = source.line(at);
                    return Some(format!("line {line} of {path} may change `{name}`"));
                }
            }
        }
        (!is_found).then(|| format!("nothing in the repositories shows what `{name}` is"))
    }
}
