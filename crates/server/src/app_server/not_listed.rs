//! The code files of a repository that no agent listed (#1776). An address in one of them would look
//! as if the server did not have it, so they are a gap in its list.

use crate::onboard::files::{has_code_ext, is_not_inspected_type, is_smart_contract_type};

/// The languages the inspection does not read yet in which a server may be written.
const NOT_READ_SERVERS: &[&str] = &[
    ".aspx", ".cshtml", ".razor", ".vb", ".fs", ".fsx", ".ex", ".exs", ".erl", ".clj", ".hs",
    ".groovy", ".jsp", ".phtml", ".lua", ".pl", ".pm",
];

/// Files that are read, sent to an agent and can hold no address.
const NO_CODE: &[&str] = &[
    ".md", ".mdx", ".txt", ".css", ".scss", ".less", ".sql", ".lock", ".csv", ".svg",
];

/// How many files were not listed, by why.
#[derive(Debug, Clone, Default)]
pub(crate) struct NotListed(Vec<(usize, &'static str)>);

impl NotListed {
    /// Count the files among `paths` that may hold an address.
    pub(crate) fn add<'p>(
        &mut self,
        why: &'static str,
        paths: impl IntoIterator<Item = &'p String>,
    ) {
        self.count(why, paths.into_iter().filter(|p| may_answer(p)).count());
    }

    pub(crate) fn count(&mut self, why: &'static str, files: usize) {
        match self.0.iter_mut().find(|(_, w)| *w == why) {
            Some((n, _)) => *n += files,
            None => self.0.push((files, why)),
        }
    }

    /// The reasons with at least one file.
    pub(crate) fn reasons(&self) -> impl Iterator<Item = (usize, &'static str)> + '_ {
        self.0.iter().copied().filter(|(files, _)| *files > 0)
    }
}

fn may_answer(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let ends = |types: &[&str]| types.iter().any(|t| lower.ends_with(t));
    if is_not_inspected_type(path) {
        return !is_smart_contract_type(path) && ends(NOT_READ_SERVERS);
    }
    has_code_ext(path) && !ends(NO_CODE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_that_may_hold_an_address_count() {
        let paths = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let mut left = NotListed::default();
        left.add(
            "too large",
            &paths(&["src/server.js", "docs/a.md", "a.css", "logo.png"]),
        );
        left.add("too large", &paths(&["src/routes.py"]));
        left.add(
            "not read",
            &paths(&["lib/router.ex", "Token.sol", "a.graphql"]),
        );
        left.add("generated", &paths(&["package-lock.json.md"]));
        assert_eq!(
            left.reasons().collect::<Vec<_>>(),
            [(2, "too large"), (1, "not read")]
        );
    }
}
