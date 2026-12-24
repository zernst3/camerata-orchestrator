//! Whether the lines an entry names show it (#1776).
//!
//! An agent that names the wrong lines may have made the entry up, so an entry is kept only when
//! its lines hold a word of its address, a name that leads to it, or for an address of the server
//! its method, a wildcard or the name of a route file. A line that only imports something shows
//! nothing.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use regex::Regex;

use super::super::address::{self, normal};
use super::super::fit::says_nothing;
use super::names::parts_of;
use super::{imports, words_of};

/// How many names may stand between a call and its address (`url`, then `ORDERS`).
const HOPS: usize = 3;

/// How many lines below a name's own line still say what it stands for.
const NAME_LINES: usize = 4;

/// What code asks of one file, read once.
pub struct File<'a> {
    pub path: &'a str,
    pub text: &'a str,
    facts: OnceCell<Facts<'a>>,
}

struct Facts<'a> {
    lines: Vec<&'a str>,
    words: HashSet<&'a str>,
    in_path: HashSet<&'a str>,
    names: OnceCell<Names<'a>>,
    spelled: OnceCell<Arc<HashSet<String>>>,
    imports: OnceCell<Vec<&'a str>>,
}

/// The words each name of a file is set to.
type Names<'a> = HashMap<&'a str, HashSet<&'a str>>;

impl<'a> File<'a> {
    pub fn new(path: &'a str, text: &'a str) -> Self {
        File {
            path,
            text,
            facts: OnceCell::new(),
        }
    }

    fn facts(&self) -> &Facts<'a> {
        self.facts.get_or_init(|| Facts {
            lines: self.text.lines().collect(),
            words: words_of(self.text).chain(words_of(self.path)).collect(),
            in_path: words_of(self.path).collect(),
            names: OnceCell::new(),
            spelled: OnceCell::new(),
            imports: OnceCell::new(),
        })
    }

    /// Every word of the file and of its path as word parts, so that its spelling says nothing.
    pub fn spelled(&self) -> Arc<HashSet<String>> {
        let facts = self.facts();
        let all = facts.spelled.get_or_init(|| {
            let words = facts.words.iter().map(|w| parts_of(w).join("_"));
            Arc::new(words.collect())
        });
        all.clone()
    }

    pub fn lines(&self) -> &[&'a str] {
        &self.facts().lines
    }

    /// Every word of the file and of its path.
    pub fn words(&self) -> &HashSet<&'a str> {
        &self.facts().words
    }

    pub fn path_words(&self) -> &HashSet<&'a str> {
        &self.facts().in_path
    }

    /// The files it names by their path, as it writes them.
    pub fn imports(&self) -> &[&'a str] {
        let facts = self.facts();
        facts
            .imports
            .get_or_init(|| imports::named(self.path, self.text))
    }

    fn names(&self) -> &Names<'a> {
        let facts = self.facts();
        facts.names.get_or_init(|| names_in(&facts.lines, |_| true))
    }

    /// Add the names of this file that are set to a text with a slash in it, as an address is.
    pub fn add_address_names(&self, all: &mut Names<'a>) {
        let lines: Vec<&'a str> = self.text.lines().collect();
        for (name, words) in names_in(&lines, holds_a_path) {
            all.entry(name).or_default().extend(words);
        }
    }
}

/// The names of the whole repository that stand for an address.
pub fn address_names<'a: 'f, 'f>(files: impl Iterator<Item = &'f File<'a>>) -> Names<'a> {
    let mut all = Names::new();
    for file in files {
        file.add_address_names(&mut all);
    }
    all
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

/// A name that is given a value, or a function: `const URL = `, `orders: `, `def url(`, `url() {`.
static SET: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x)
        \b(?:function|def|fn|func|fun|const|let|var|val|static|final|readonly)\s+(?:mut\s+)?(\w+)
        | ^\W*(?:(?:export|public|private|protected|static|async|default)\s+)*
          (\w+)\s*(?: (?::[^=:]*)?=[^=>] | :[^:] | \([^()]*\)[^;(]*\{\s*$ )
        ",
    )
});

/// `orders: '/orders'` inside a line that sets several.
static PAIR: LazyLock<Regex> =
    LazyLock::new(|| regex(r#"\b(\w+)\s*[:=]\s*(?:["'`]([^"'`]*)["'`])"#));

static PATH: LazyLock<Regex> = LazyLock::new(|| regex(r#"["'`][^"'`]*/[^"'`]*["'`]"#));

fn holds_a_path(line: &str) -> bool {
    PATH.is_match(line)
}

/// The names set in `lines` with the words they are set to, of the lines `wanted` picks.
fn names_in<'a>(lines: &[&'a str], wanted: impl Fn(&str) -> bool) -> Names<'a> {
    let mut out = Names::new();
    // The name whose value may go on, and for how many more lines.
    let mut open: Option<(&'a str, usize)> = None;
    for line in lines {
        if imports_only(line) {
            continue;
        }
        for pair in PAIR.captures_iter(line).filter(|_| wanted(line)) {
            if let (Some(name), Some(value)) = (pair.get(1), pair.get(2)) {
                let words = words_of(value.as_str());
                out.entry(name.as_str()).or_default().extend(words);
            }
        }
        let set = SET.captures(line).and_then(|c| c.get(1).or(c.get(2)));
        match set {
            Some(name) => {
                if wanted(line) {
                    let words = words_of(&line[name.end()..]);
                    out.entry(name.as_str()).or_default().extend(words);
                }
                let goes_on = line
                    .trim_end()
                    .ends_with(['{', '(', '[', '=', '>', ':', '+']);
                open = goes_on.then_some((name.as_str(), NAME_LINES));
            }
            None => {
                let Some((name, left)) = open else { continue };
                if wanted(line) {
                    out.entry(name).or_default().extend(words_of(line));
                }
                open = (left > 1).then_some((name, left - 1));
            }
        }
    }
    out
}

/// Whether the line only brings names in from another file.
pub fn imports_only(line: &str) -> bool {
    static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"(?x) ^\s*(?:
            import\s+(?:[\w*{"'(.]).*
            | export\s+(?:type\s+)?(?:\*|\{[^}]*\}).*\bfrom\s+["'].*
            | \}\s*from\s+["'].*
            | from\s+[\w.]+\s+import\b.*
            | (?:pub\s+)?use\s+[\w\\:]+(?:::|\\).*;
            | using\s+(?:static\s+)?[\w.]+;
            | \#include\b.*
            | require(?:_relative)?\s+["'].*
            | (?:const|let|var)\s+[^=]+=\s*require\(["'][^"']*["']\)\s*;?
            )\s*$"#,
        )
    });
    IMPORT.is_match(line)
}

/// The lines of an entry that say something.
pub struct Lines<'a> {
    lines: Vec<&'a str>,
    words: HashSet<&'a str>,
}

impl<'a> Lines<'a> {
    /// `None` when every line is empty or only imports something.
    pub fn of(lines: &[&'a str]) -> Option<Self> {
        let lines: Vec<&'a str> = lines
            .iter()
            .copied()
            .filter(|l| !l.trim().is_empty() && !imports_only(l))
            .collect();
        (!lines.is_empty()).then(|| Lines {
            words: lines.iter().flat_map(|l| words_of(l)).collect(),
            lines,
        })
    }

    pub fn words(&self) -> &HashSet<&'a str> {
        &self.words
    }

    /// Whether they hold one of the words, of the ones that say something when there are such.
    pub fn show_one_of(&self, words: &[&str]) -> bool {
        telling(words).any(|w| self.words.contains(w))
    }

    /// Whether they hold a name that is set to one of the words, in the entry's own file or, for
    /// an address, anywhere in the code.
    pub fn lead_to(&self, words: &[&str], file: &File<'a>, all: &Names<'a>) -> bool {
        let wanted: HashSet<&str> = telling(words).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut names: Vec<&str> = self.words.iter().copied().collect();
        for _ in 0..HOPS {
            let mut next = Vec::new();
            for name in names {
                if !seen.insert(name) {
                    continue;
                }
                let sets = [file.names().get(name), all.get(name)];
                for word in sets.into_iter().flatten().flatten() {
                    if wanted.contains(word) {
                        return true;
                    }
                    next.push(*word);
                }
            }
            names = next;
        }
        false
    }

    /// Whether they show the method an address of the server answers.
    pub fn show_method(&self, method: &str) -> bool {
        const EVERY: &[&str] = &["all", "any", "requestmapping"];
        self.words.iter().any(|word| {
            let word = word.to_ascii_lowercase();
            if method == "*" {
                return EVERY.contains(&word.as_str());
            }
            let method = method.to_ascii_lowercase();
            let forms = ["{}", "{}mapping", "http{}", "map{}", "do{}"];
            forms.iter().any(|form| word == form.replace("{}", &method))
        })
    }

    /// Whether they show, between quotes, exactly this address.
    pub fn quote(&self, address: &str) -> bool {
        static QUOTED: LazyLock<Regex> =
            LazyLock::new(|| regex(r#""([^"]*)"|'([^']*)'|`([^`]*)`"#));
        self.lines.iter().any(|line| {
            QUOTED.captures_iter(line).any(|c| {
                let text = (1..=3).find_map(|at| c.get(at)).map_or("", |m| m.as_str());
                normal(text).is_ok_and(|one| one == address)
            })
        })
    }

    /// Whether they name the body or the query of a request, or something that checks it.
    pub fn name_a_body(&self) -> bool {
        static BODY: LazyLock<Regex> = LazyLock::new(|| {
            regex(
                r"(?i)body|query|payload|form|dto|input|schema|parse|valid|searchparams|\breq(?:uest)?\b[\s.()]*json",
            )
        });
        self.lines.iter().any(|line| BODY.is_match(line))
    }

    /// The names the lines read from the path of the request, and the ones they read from its
    /// body or its query.
    pub fn read_from_path_and_body(&self) -> (HashSet<&'a str>, HashSet<&'a str>) {
        let of = |from: &str| {
            // `params.id`, `params["id"]` and `const { id, team: t } = req.params`.
            let one = regex(&format!(
                r#"\b(?:{from})\)?(?:\?)?(?:\.(\w+)|\[["'](\w+)["']\])"#
            ));
            let many = regex(&format!(
                r"\{{([^{{}}]*)\}}\s*(?::[^=]*)?=\s*[\w\s.()]*\b(?:{from})\b(?:\(\))?\)?\s*;?\s*$"
            ));
            let mut names: HashSet<&'a str> = HashSet::new();
            for line in &self.lines {
                for c in one.captures_iter(line) {
                    names.extend(c.get(1).or(c.get(2)).map(|m| m.as_str()));
                }
                for list in many.captures_iter(line).filter_map(|c| c.get(1)) {
                    let each = list.as_str().split(',');
                    names.extend(each.filter_map(|name| words_of(name).next()));
                }
            }
            names
        };
        (of("params"), of("body|query|payload|json"))
    }
}

/// The words that say which address it is. When there are none, all of them.
fn telling<'w>(words: &'w [&'w str]) -> impl Iterator<Item = &'w str> {
    let none = words.iter().all(|w| says_nothing(w));
    words
        .iter()
        .copied()
        .filter(move |w| none || !says_nothing(w))
}

/// Whether the framework reads the address from the file's own path, as Next.js does.
pub fn is_route_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    matches!(stem, "route" | "+server")
        || path.contains('[')
        || ["pages/api/", "server/api/", "server/routes/"]
            .iter()
            .any(|folder| path.starts_with(folder) || path.contains(&format!("/{folder}")))
}

/// The words of an address, `None` when the code does not show it.
pub fn address_words(address: Option<&String>) -> Vec<&str> {
    address.map_or_else(Vec::new, |a| address::words(a).collect())
}
