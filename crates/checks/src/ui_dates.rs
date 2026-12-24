//! `UtcDatesChecker`: the deterministic edge of `UI-UTC-DATES-1` ("times are shown in a time zone
//! chosen on purpose, and a plain date is never moved to another day"). The rule text is
//! `crates/rules/principles/ui/ui-utc-dates-1.toml`.
//!
//! # What this checks
//!
//! Calls that format a date in the zone of the machine they run on: `toLocaleString`,
//! `toLocaleDateString`, `toLocaleTimeString` and `Intl.DateTimeFormat` without a `timeZone`. Who
//! formats, a shared helper or each screen, is a free choice, so the call alone is no fault. What
//! decides is where it runs ([`place`]):
//!
//! - on a server: a [`ViolationGrade::Defect`], people see the server's clock;
//! - only in the browser: correct, it uses the viewer's own clock;
//! - not shown (a component that the server may render first, a library): held as
//!   [`ViolationGrade::Review`], with the reason in the message.
//!
//! One shape is a defect wherever it runs: `new Date('2000-05-01')` is midnight UTC, and shown in
//! a local zone it is the day before west of Greenwich. When only the name of the value says that
//! it is a plain date (`new Date(user.birthday)`), the call is held for review.
//!
//! Not reported: a call that names its time zone; `toLocaleString` on anything that is not
//! recognizably a date, because numbers have the same method;
//! `Intl.DateTimeFormat().resolvedOptions()`, which only reads the viewer's zone; tests, stories
//! and build output.

pub(crate) mod place;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use tree_sitter::Node;

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use crate::clone_rules::split_words;
use crate::dead_code_checker::manifests::Packages;
use crate::extract::ecma_walk::{descendants, line, named_children, parse_path, text, unquote};
use crate::extract::paths::is_test_path;
use place::Place;

pub const RULE_UI_UTC_DATES: &str = "UI-UTC-DATES-1";

const RULE_IDS: &[&str] = &[RULE_UI_UTC_DATES];

const INTEREST_GLOBS: &[&str] = &["**/*.ts", "**/*.tsx", "**/*.js", "**/*.jsx"];

/// The methods that format a date in the machine's zone unless told otherwise.
const LOCALE_METHODS: &[&str] = &["toLocaleString", "toLocaleDateString", "toLocaleTimeString"];

const INTL: &str = "Intl.DateTimeFormat";

/// Options that only a date takes: they tell a date from a number in `toLocaleString`.
const DATE_OPTIONS: &[&str] = &[
    "dateStyle",
    "timeStyle",
    "weekday",
    "era",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
    "hour12",
    "timeZoneName",
];

/// Words in a name that say that the value is a date.
const DATE_WORDS: &[&str] = &[
    "date",
    "time",
    "timestamp",
    "at",
    "day",
    "now",
    "deadline",
    "created",
    "updated",
    "expires",
    "expiry",
    "birthday",
    "dob",
    "d",
    "dt",
    "ts",
];

/// Words in a name that say that the value is a day without a time.
const PLAIN_DATE_WORDS: &[&str] = &["birthday", "birthdate", "birth", "dob", "due", "holiday"];

/// Path fragments that mark vendor and build output.
const SKIP_PATH_FRAGMENTS: &[&str] = &["node_modules/", "/dist/", "/build/", "/.next/", ".min.js"];

pub struct UtcDatesChecker;

impl ArchChecker for UtcDatesChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let packages = Packages::load(repo.files);
        repo.files
            .iter()
            .filter(|(path, content)| may_format_a_date(path, content))
            .flat_map(|(path, content)| violations_in_file(path, content, &packages))
            .collect()
    }

    /// The manifests above each file that formats a date: they say whether the package has a
    /// server.
    fn extra_interest_paths(&self, files: &[(String, String)]) -> Vec<String> {
        let mut wanted: Vec<String> = files
            .iter()
            .filter(|(path, content)| may_format_a_date(path, content))
            .flat_map(|(path, _)| {
                std::iter::once("")
                    .chain(path.match_indices('/').map(|(at, _)| &path[..=at]))
                    .map(|folder| format!("{folder}package.json"))
                    .collect::<Vec<_>>()
            })
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        wanted
    }
}

fn may_format_a_date(path: &str, content: &str) -> bool {
    crate::arch_checker::matches_any_glob(INTEREST_GLOBS, path)
        && !SKIP_PATH_FRAGMENTS.iter().any(|frag| path.contains(frag))
        && !is_test_path(path)
        && !path.contains(".stories.")
        && (content.contains("toLocale") || content.contains(INTL))
}

/// Why a call is reported.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// A day written as a literal is read as midnight UTC.
    PlainDate,
    /// The call runs on a server.
    Server,
    /// The name says that the value is a day without a time.
    MaybePlainDate,
    /// The options are not seen, so they may name a zone.
    UnseenOptions,
    /// Nothing shows where the call runs.
    UnknownPlace,
}

fn violations_in_file(path: &str, source: &str, packages: &Packages) -> Vec<ArchViolation> {
    let Some(tree) = parse_path(path, source) else {
        return Vec::new();
    };
    let file_place = place::of_file(path, source, &tree, packages);
    // One finding for each line; a certain one wins.
    let mut lines: BTreeMap<usize, ArchViolation> = BTreeMap::new();
    for node in descendants(tree.root_node()) {
        let Some(call) = DateCall::read(node, source) else {
            continue;
        };
        let place = place::of_call(node, source, file_place);
        let Some(reason) = call.reason(place, source) else {
            continue;
        };
        let found = violation(path, line(node), &call.name, reason);
        match lines.get(&found.line) {
            Some(kept) if kept.grade == ViolationGrade::Defect => {}
            Some(_) if found.grade != ViolationGrade::Defect => {}
            _ => {
                lines.insert(found.line, found);
            }
        }
    }
    lines.into_values().collect()
}

/// One call that formats a date with no time zone in sight.
struct DateCall<'t> {
    name: String,
    /// What a locale method is called on.
    receiver: Option<Node<'t>>,
    options_unseen: bool,
}

impl<'t> DateCall<'t> {
    fn read(node: Node<'t>, source: &str) -> Option<Self> {
        if !matches!(node.kind(), "call_expression" | "new_expression") {
            return None;
        }
        let callee = node
            .child_by_field_name("function")
            .or_else(|| node.child_by_field_name("constructor"))?;
        let args = node
            .child_by_field_name("arguments")
            .map(named_children)
            .unwrap_or_default();
        let options = Options::read(args.get(1).copied(), source);
        if options.names_a_zone {
            return None;
        }
        if text(callee, source) == INTL {
            let only_reads = node
                .parent()
                .is_some_and(|p| text(p, source).ends_with(".resolvedOptions"));
            return (!only_reads).then(|| Self {
                name: INTL.to_string(),
                receiver: None,
                options_unseen: options.unseen,
            });
        }
        if callee.kind() != "member_expression" {
            return None;
        }
        let name = text(callee.child_by_field_name("property")?, source);
        let receiver = callee.child_by_field_name("object")?;
        if !LOCALE_METHODS.contains(&name)
            || (name == "toLocaleString" && !options.of_a_date && !is_a_date(receiver, source))
        {
            return None;
        }
        Some(Self {
            name: name.to_string(),
            receiver: Some(receiver),
            options_unseen: options.unseen,
        })
    }

    fn reason(&self, place: Place, source: &str) -> Option<Reason> {
        // The single argument of `new Date(..)`.
        let read_from = self.receiver.and_then(|r| new_date_argument(r, source));
        if read_from.is_some_and(|a| a.kind() == "string" && is_plain_date(text(a, source))) {
            return Some(if self.options_unseen {
                Reason::UnseenOptions
            } else {
                Reason::PlainDate
            });
        }
        match place {
            Place::Server if self.options_unseen => Some(Reason::UnseenOptions),
            Place::Server => Some(Reason::Server),
            _ if read_from.is_some_and(|a| is_named_like_a_plain_date(a, source)) => {
                Some(Reason::MaybePlainDate)
            }
            Place::Browser => None,
            Place::Unknown if self.options_unseen => Some(Reason::UnseenOptions),
            Place::Unknown => Some(Reason::UnknownPlace),
        }
    }
}

/// What the options object of a call says.
#[derive(Default)]
struct Options {
    names_a_zone: bool,
    of_a_date: bool,
    /// The options come from a name, a call or a spread.
    unseen: bool,
}

impl Options {
    fn read(options: Option<Node<'_>>, source: &str) -> Self {
        let mut read = Self::default();
        let Some(options) = options else {
            return read;
        };
        if options.kind() != "object" {
            read.unseen = true;
            return read;
        }
        for member in named_children(options) {
            let key = match member.kind() {
                "pair" => member.child_by_field_name("key"),
                "shorthand_property_identifier" => Some(member),
                "spread_element" => {
                    read.unseen = true;
                    None
                }
                _ => None,
            };
            let key = key.map_or("", |k| unquote(text(k, source)));
            read.names_a_zone |= key == "timeZone";
            read.of_a_date |= DATE_OPTIONS.contains(&key);
        }
        read
    }
}

/// The argument of `new Date(x)` when it has exactly one.
fn new_date_argument<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let node = unwrapped(node);
    if node.kind() != "new_expression"
        || text(node.child_by_field_name("constructor")?, source) != "Date"
    {
        return None;
    }
    match named_children(node.child_by_field_name("arguments")?)[..] {
        [only] => Some(only),
        _ => None,
    }
}

fn unwrapped(mut node: Node<'_>) -> Node<'_> {
    while matches!(
        node.kind(),
        "parenthesized_expression" | "non_null_expression" | "as_expression"
    ) {
        let Some(inner) = node.named_child(0) else {
            break;
        };
        node = inner;
    }
    node
}

/// `'2000-05-01'`: the form that `new Date` reads as midnight UTC.
fn is_plain_date(literal: &str) -> bool {
    let value = unquote(literal);
    value.len() == 10
        && value.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

/// The words of the last name in a chain: `created`, `at` for `order.createdAt`.
fn last_name_words(node: Node<'_>, source: &str) -> Vec<String> {
    let node = unwrapped(node);
    let name = match node.kind() {
        "identifier" => Some(node),
        "member_expression" => node.child_by_field_name("property"),
        _ => None,
    };
    name.map(|n| split_words(text(n, source)))
        .unwrap_or_default()
}

fn is_a_date(receiver: Node<'_>, source: &str) -> bool {
    let node = unwrapped(receiver);
    let made_here = node.kind() == "new_expression"
        && node
            .child_by_field_name("constructor")
            .is_some_and(|c| text(c, source) == "Date");
    made_here
        || last_name_words(node, source)
            .iter()
            .any(|w| DATE_WORDS.contains(&w.as_str()))
}

fn is_named_like_a_plain_date(value: Node<'_>, source: &str) -> bool {
    last_name_words(value, source)
        .iter()
        .any(|w| PLAIN_DATE_WORDS.contains(&w.as_str()))
}

fn violation(path: &str, line: usize, call: &str, reason: Reason) -> ArchViolation {
    let (grade, message) = match reason {
        Reason::PlainDate => (
            ViolationGrade::Defect,
            format!(
                "`{call}` shows a plain date that `new Date` reads as midnight UTC, so everyone \
                 west of Greenwich sees the day before. Show the date as it is stored, or format \
                 it with `timeZone: 'UTC'`."
            ),
        ),
        Reason::Server => (
            ViolationGrade::Defect,
            format!(
                "`{call}` runs on the server and names no time zone, so people see the time on \
                 the server's clock. Name the zone with the `timeZone` option, or format the time \
                 in the browser after the page has loaded."
            ),
        ),
        Reason::MaybePlainDate => (
            ViolationGrade::Review,
            format!(
                "`{call}` formats a value whose name says that it is a day without a time. If it \
                 is stored as a date, `new Date` reads it as midnight UTC, and everyone west of \
                 Greenwich sees the day before. [needs review: the code here does not show what \
                 the value holds; a value with a time is correct]"
            ),
        ),
        Reason::UnseenOptions => (
            ViolationGrade::Review,
            format!(
                "`{call}` names no time zone here, so it may show the clock of the machine it \
                 runs on. [needs review: its options come from elsewhere and may name the zone]"
            ),
        ),
        Reason::UnknownPlace => (
            ViolationGrade::Review,
            format!(
                "`{call}` names no time zone. Where the server runs it, people see the server's \
                 clock; name the zone, or format the time in the browser after the page has \
                 loaded. [needs review: the code here does not show whether it runs on the \
                 server; in code that runs only in the browser it is correct]"
            ),
        ),
    };
    ArchViolation {
        grade,
        rule_id: RULE_UI_UTC_DATES.to_string(),
        file: path.to_string(),
        line,
        object: Some(call.to_string()),
        severity: SEVERITY_MEDIUM,
        message,
    }
}
