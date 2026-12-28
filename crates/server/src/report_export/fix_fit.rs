//! The general advice of a rule, cut to what the inspected repository uses.
//!
//! A rule's text speaks to every stack at once: "in Python use `hmac.compare_digest`, in Django
//! `constant_time_compare`". In the ticket of a TypeScript app that reads like a form nobody filled
//! in. [`Stack::fit`] leaves out what names a language or a framework this repository does not use:
//! first the item of a list, then the part in brackets, then the whole sentence. The rule texts
//! themselves are frozen, so this happens when the text is printed.
//!
//! What a repository uses comes from the engine's own detection ([`crate::onboard::RepoStack`]).
//! A repository it detected nothing for gets the text as it is, and a name this module does not
//! know is never a reason to leave something out.
//!
//! To add a language or a framework, add one line to [`NAMES`].

use std::collections::HashMap;

use crate::onboard::{Finding, ScanReport};

/// A name of a language, a framework or a library as the rule texts write it.
struct Name {
    written: &'static str,
    /// The labels of the engine's detection, any of which says that the repository uses it: the
    /// framework's own label where the engine detects it, else its languages.
    used_with: &'static [&'static str],
}

const JS: &[&str] = &["JavaScript", "TypeScript", "Vue", "Svelte"];
const PYTHON: &[&str] = &["Python"];
const RUBY: &[&str] = &["Ruby"];
const PHP: &[&str] = &["PHP"];
const JVM: &[&str] = &["Java", "Kotlin"];
const DOTNET: &[&str] = &["C#", ".NET", "ASP.NET"];
const GO: &[&str] = &["Go"];
const RUST: &[&str] = &["Rust"];

const fn name(written: &'static str, used_with: &'static [&'static str]) -> Name {
    Name { written, used_with }
}

const NAMES: &[Name] = &[
    name("JavaScript", JS),
    name("TypeScript", JS),
    name("Node.js", JS),
    name("Next.js", &["Next.js"]),
    name("React", &["React", "Next.js"]),
    name("Express", &["Express"]),
    name("NestJS", &["NestJS"]),
    name("Nuxt", &["Vue"]),
    name("Vue", &["Vue"]),
    name("SvelteKit", &["Svelte"]),
    name("Svelte", &["Svelte"]),
    name("Angular", &["Angular"]),
    name("Fastify", JS),
    name("Prisma", &["Prisma", "Prisma on MongoDB"]),
    name("Drizzle", &["Drizzle"]),
    name("TypeORM", &["TypeORM"]),
    name("Sequelize", &["Sequelize"]),
    name("Knex", &["Knex"]),
    name("Mongoose", &["Mongoose"]),
    name("Postgres.js", &["Postgres.js"]),
    name("Python", PYTHON),
    name("Django", &["Django"]),
    name("Flask", &["Flask"]),
    name("FastAPI", &["FastAPI"]),
    name("Pydantic", &["Pydantic", "FastAPI"]),
    name("SQLAlchemy", &["SQLAlchemy"]),
    name("Psycopg", PYTHON),
    name("marshmallow", PYTHON),
    name("httpx", PYTHON),
    name("sqlite3", PYTHON),
    name("Ruby", RUBY),
    name("Rails", &["Rails"]),
    name("ActiveRecord", &["Rails"]),
    name("PHP", PHP),
    name("Laravel", PHP),
    name("Symfony", PHP),
    name("Java", JVM),
    name("Kotlin", JVM),
    name("Spring", &["Spring"]),
    name("Hibernate", JVM),
    name("Reactor", JVM),
    name("C#", DOTNET),
    name(".NET", DOTNET),
    name("ASP.NET", DOTNET),
    name("Entity Framework", DOTNET),
    name("Go", GO),
    name("GORM", &["GORM"]),
    name("Rust", RUST),
    name("Swift", &["Swift"]),
    name("Dart", &["Dart"]),
    name("Flutter", &["Dart"]),
];

/// The words that lead into an item of a list ("in Flask use ...").
const LEADS: &[&str] = &["in", "on", "with", "for", "under"];

/// What one repository uses, by the engine's detection.
#[derive(Debug, Clone, Default)]
pub(crate) struct Stack {
    labels: Vec<String>,
}

/// Where a finding carries the detected labels of its repository while a package is made, so every
/// text of a rule is fitted in the one place that resolves it. Never stored: it is set on the
/// export's own copy of the rows ([`note_the_stack`]).
const STACK_CAPTURE: &str = "export_repo_stack";

/// Put the stack of its repository on every finding of `report`.
pub(crate) fn note_the_stack(report: &mut ScanReport) {
    let labels: HashMap<&str, String> = report
        .stacks
        .iter()
        .map(|s| {
            let all: Vec<&str> = (s.languages.iter().chain(&s.frameworks))
                .map(String::as_str)
                .collect();
            (s.repo.as_str(), all.join("\n"))
        })
        .filter(|(_, labels)| !labels.is_empty())
        .collect();
    for f in &mut report.findings {
        if let Some(labels) = labels.get(f.repo.as_str()) {
            f.captures.insert(STACK_CAPTURE.to_string(), labels.clone());
        }
    }
}

/// `text`, the advice of the rule `rule` (its id and title), for the place of `f`.
pub(crate) fn for_row(f: &Finding, rule: &str, text: &str) -> String {
    let text = for_the_kind_of_file(&f.path, text);
    match f.captures.get(STACK_CAPTURE) {
        Some(labels) => Stack::of(labels.split('\n')).fit(rule, &text),
        None => text,
    }
}

impl Stack {
    pub(crate) fn of<'a>(labels: impl Iterator<Item = &'a str>) -> Self {
        Self {
            labels: labels.map(str::to_string).collect(),
        }
    }

    /// Whether the repository uses what `n` names. A rule about a framework that fired is about a
    /// framework in use, whatever the detection says: `rule` is its id and title.
    fn uses(&self, n: &Name, rule: &str) -> bool {
        let rule = rule.to_ascii_lowercase().replace("csharp", "c#");
        let in_the_rule = |label: &str| {
            rule.split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '#'))
                .any(|word| word.eq_ignore_ascii_case(label))
        };
        n.used_with
            .iter()
            .any(|label| self.labels.iter().any(|l| l == label) || in_the_rule(label))
            || in_the_rule(n.written)
    }

    /// `text` without what is only for a language or a framework this repository does not use.
    /// When nothing else is left the text stays whole: some advice is better than none.
    pub(crate) fn fit(&self, rule: &str, text: &str) -> String {
        let unused: Vec<&str> = NAMES
            .iter()
            .filter(|n| text.contains(n.written) && !self.uses(n, rule))
            .map(|n| n.written)
            .collect();
        if self.labels.is_empty() || unused.is_empty() {
            return text.to_string();
        }
        let paragraphs: Vec<String> = text
            .split("\n\n")
            .map(|paragraph| {
                sentences(paragraph)
                    .into_iter()
                    .filter_map(|s| fit_sentence(s, &unused))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|p| !p.is_empty())
            .collect();
        if paragraphs.is_empty() {
            return text.to_string();
        }
        paragraphs.join("\n\n")
    }
}

/// What `text` names that `stack` does not use, for the test over the whole library.
#[cfg(test)]
pub(crate) fn names_unused(stack: &Stack, rule: &str, text: &str) -> Vec<&'static str> {
    NAMES
        .iter()
        .filter(|n| !stack.uses(n, rule) && mentions(text, &[n.written]))
        .map(|n| n.written)
        .collect()
}

/// The places in `text` that are prose and stand in no bracket: a separator elsewhere belongs to
/// a piece of code or to an aside.
fn at_top_level(text: &str) -> Vec<bool> {
    let mut depth = 0usize;
    let mut code = false;
    text.bytes()
        .map(|b| {
            match b {
                b'`' => code = !code,
                b'(' if !code => depth += 1,
                b')' if !code => depth = depth.saturating_sub(1),
                _ => return !code && depth == 0,
            }
            false
        })
        .collect()
}

/// The sentences of one paragraph.
fn sentences(text: &str) -> Vec<&str> {
    let top = at_top_level(text);
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    for at in 0..bytes.len() {
        // A sentence may end inside its last bracket or code span: `(...).` ends outside.
        if !(matches!(bytes[at], b'.' | b'!' | b'?' | b';') && top[at])
            || bytes.get(at + 1) != Some(&b' ')
        {
            continue;
        }
        let next = text[at + 2..].chars().next();
        let starts = next.is_some_and(|c| c.is_uppercase() || c == '`' || c.is_ascii_digit());
        // "1." numbers the sentence after it.
        let is_number = text[from..at].trim().bytes().all(|b| b.is_ascii_digit());
        if starts && !is_number {
            out.push(text[from..=at].trim());
            from = at + 2;
        }
    }
    out.push(text[from..].trim());
    out.retain(|s| !s.is_empty());
    out
}

/// Whether `text` names one of `names` in its prose. `known` is every name of this module, so that
/// `.NET` is not found in `ASP.NET`.
fn mentions(text: &str, names: &[&str]) -> bool {
    names.iter().any(|name| first_mention(text, name).is_some())
}

fn first_mention(text: &str, name: &str) -> Option<usize> {
    let mut code = false;
    let mut spans = Vec::with_capacity(text.len());
    for b in text.bytes() {
        code ^= b == b'`';
        spans.push(code || b == b'`');
    }
    text.match_indices(name).map(|(at, _)| at).find(|&at| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        let whole =
            |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '.');
        let ends = after.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        // "Go" is a verb too: the language stands after "in", "for" or "a".
        let is_the_language = name != "Go"
            || ["in ", "for ", "a ", "with "]
                .iter()
                .any(|w| text[..at].ends_with(w));
        // "React to ..." is a verb as well.
        let is_a_verb = at == 0 && text[name.len()..].starts_with(" to ");
        whole(before) && ends && is_the_language && !is_a_verb && !spans[at]
    })
}

/// Every name of this module that stands in `text`.
fn any_mention(text: &str) -> bool {
    NAMES
        .iter()
        .any(|n| first_mention(text, n.written).is_some())
}

/// `sentence` without what is only for one of `unused`; `None` when all of it is.
fn fit_sentence(sentence: &str, unused: &[&str]) -> Option<String> {
    if !mentions(sentence, unused) {
        return Some(sentence.to_string());
    }
    let (body, end) = match sentence.char_indices().next_back() {
        Some((at, c)) if ".!?;".contains(c) => sentence.split_at(at),
        _ => (sentence, ""),
    };
    let body = without_asides(body, unused);
    let top = at_top_level(&body);
    // What leads into a list after a colon stays whole or the sentence goes.
    let colon = body
        .match_indices(": ")
        .map(|(at, _)| at)
        .find(|&at| top[at]);
    let fitted = match colon {
        Some(at) if mentions(&body[..at], unused) => return None,
        Some(at) => {
            let list = fit_list(&body[at + 2..], unused, true);
            let list = list.map(|l| format!(": {l}")).unwrap_or_default();
            format!("{}{list}", &body[..at])
        }
        None => fit_list(&body, unused, false)?,
    };
    let fitted = fitted.trim().trim_end_matches([',', ';']).trim_end();
    // "In Django." and "If only a type is needed." are what is left of a sentence.
    let cut = fitted.len() < body.len();
    let half = ["If ", "When ", "Where "]
        .iter()
        .any(|w| fitted.starts_with(w))
        && !fitted.contains(", ");
    let is_a_rest = cut && (half || fitted.split_whitespace().count() < 3);
    if is_a_rest || mentions(fitted, unused) {
        return None;
    }
    let end = if end.is_empty() { "." } else { end };
    Some(format!("{}{end}", capital(fitted)))
}

/// `text` with its brackets cut to what is used; one that is left empty goes.
fn without_asides(text: &str, unused: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut code = false;
    while let Some(at) = rest.find(['(', '`']) {
        if rest[at..].starts_with('`') {
            code = !code;
            out.push_str(&rest[..=at]);
            rest = &rest[at + 1..];
            continue;
        }
        let Some(len) = (!code).then(|| closing(&rest[at..])).flatten() else {
            out.push_str(&rest[..=at]);
            rest = &rest[at + 1..];
            continue;
        };
        out.push_str(&rest[..at]);
        let aside = &rest[at + 1..at + len];
        if !mentions(aside, unused) {
            out.push_str(&rest[at..=at + len]);
        } else if let Some(kept) = fit_list(aside, unused, true).filter(|k| !mentions(k, unused)) {
            out.push_str(&format!("({kept})"));
        } else {
            out.truncate(out.trim_end().len());
        }
        rest = &rest[at + len + 1..];
    }
    out.push_str(rest);
    out
}

/// Where the bracket at the start of `text` closes.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut code = false;
    text.bytes().position(|b| {
        match b {
            b'`' => code = !code,
            b'(' if !code => depth += 1,
            b')' if !code => depth -= 1,
            _ => {}
        }
        depth == 0
    })
}

/// One item of a list with the separator in front of it.
struct Item<'t> {
    before: &'t str,
    text: String,
    /// It names something of [`NAMES`].
    names: bool,
    /// Everything it names is unused.
    drop: bool,
}

/// `text` less the items that are only for something unused. `is_list` says that it is nothing but
/// a list (after a colon or in brackets); otherwise it is a sentence, which has to stay one:
/// `None` when its beginning goes, or a clause of it that is no aside.
fn fit_list(text: &str, unused: &[&str], is_list: bool) -> Option<String> {
    let items = items(text, unused, is_list);
    let first_kept = items.iter().position(|i| !i.drop)?;
    if !is_list {
        let begins_again = first_kept > 0 && !starts_with_a_lead(&items[first_kept].text);
        let holds_the_sentence = |i: &Item| i.drop && !is_an_aside(&i.text, unused);
        if begins_again || (first_kept == 0 && items.iter().any(holds_the_sentence)) {
            return None;
        }
    }
    let last_kept = items.iter().rposition(|i| !i.drop)?;
    let dropped_and = items[last_kept..]
        .iter()
        .find(|i| i.drop && [" and ", " or "].contains(&i.before))
        .map(|i| i.before);
    let mut out = String::new();
    // The words that lead into a list stay when its first items go: "with `a` in X, `b` in Y".
    let mut lead: Option<String> = None;
    let mut kept_names = 0;
    for (i, item) in items.iter().enumerate() {
        if item.drop {
            if lead.is_none() && kept_names == 0 {
                lead = lead_of(&item.text).map(str::to_string);
            }
            continue;
        }
        let follows_a_dropped = i > 0 && items[i - 1].drop;
        let before = match dropped_and {
            _ if out.is_empty() => "",
            // "a in X, b in Y and c in Z" without the last is "a in X and b in Y".
            Some(and) if i == last_kept && kept_names > 0 && item.names => and,
            // " or `b` in Y" is a next item, and no "or" is left to join it to.
            _ if follows_a_dropped && item.names && kept_names == 0 => ", ",
            // "a value, such as `x` in Y, changes" is "a value changes".
            _ if follows_a_dropped && items[i - 1].text.starts_with("such as ") => " ",
            _ => item.before,
        };
        out.push_str(before);
        let bare = item.text.starts_with('`')
            || ["a ", "an ", "the "]
                .iter()
                .any(|w| item.text.starts_with(w));
        out.push_str(&lead.take().filter(|_| bare).unwrap_or_default());
        out.push_str(&item.text);
        kept_names += usize::from(item.names);
    }
    Some(out)
}

/// What stands in front of the thing an item names: "with " of "with `supertest`".
fn lead_of(item: &str) -> Option<&str> {
    let lead = &item[..item.find('`')?];
    (lead.split_whitespace().count() == 1).then_some(lead)
}

/// "in Django ...": the name leads the item.
fn starts_with_a_lead(item: &str) -> bool {
    let mut words = item.split_whitespace();
    let first = words.next().unwrap_or_default().to_ascii_lowercase();
    LEADS.contains(&first.as_str()) && any_mention(&words.take(3).collect::<Vec<_>>().join(" "))
}

/// Whether a clause can go without its sentence: what it names is where something holds ("... in
/// Django") or the clause is little more than the name.
fn is_an_aside(clause: &str, unused: &[&str]) -> bool {
    clause.split_whitespace().count() <= 2
        || unused.iter().any(|name| {
            first_mention(clause, name).is_some_and(|at| {
                let word = clause[..at]
                    .split_whitespace()
                    .next_back()
                    .unwrap_or_default();
                LEADS.contains(&word.to_ascii_lowercase().as_str())
            })
        })
}

/// `text` split at its separators.
fn pieces(text: &str) -> Vec<(&str, &str)> {
    const SEPARATORS: [&str; 8] = [
        ", and ", ", or ", ", so ", ", but ", "; ", ", ", " and ", " or ",
    ];
    let top = at_top_level(text);
    let mut out = Vec::new();
    let (mut from, mut before, mut at) = (0, "", 0);
    while at < text.len() {
        let separator = SEPARATORS
            .iter()
            .find(|s| top[at] && text.is_char_boundary(at) && text[at..].starts_with(**s));
        let Some(s) = separator else {
            at += 1;
            continue;
        };
        out.push((before, &text[from..at]));
        before = &text[at..at + s.len()];
        at += s.len();
        from = at;
    }
    out.push((before, &text[from..]));
    out
}

/// The items of `text`: a piece with no name of its own goes with the item it belongs to.
fn items<'t>(text: &'t str, unused: &[&str], is_list: bool) -> Vec<Item<'t>> {
    let mut out: Vec<Item<'t>> = Vec::new();
    // Whether the last item with a name began with it, so that what follows is about it too.
    let mut leads = false;
    for (before, piece) in pieces(text) {
        let names = any_mention(piece);
        if before == ", so " {
            leads = false;
        }
        let of_the_last = explains(piece)
            || (!names && leads)
            || (!names
                && is_list
                && out.last().is_some_and(|i| i.names)
                && (before == " and " || (before == " or " && is_a_word_or_two(piece))));
        if let Some(last) = out.last_mut().filter(|_| of_the_last) {
            last.text.push_str(before);
            last.text.push_str(piece);
            last.names |= names;
            continue;
        }
        let mut item = Item {
            before,
            text: piece.to_string(),
            names,
            drop: false,
        };
        if names {
            leads = starts_with_a_lead(piece);
            // "`filter()`, `count()` and `sum()` in Django" is one item.
            let mut joined = !leads && [" and ", " or "].contains(&before);
            while joined
                && out
                    .last()
                    .is_some_and(|i| !i.names && (is_list || is_short(&i.text)))
            {
                let first = out.pop().expect("there is a last item");
                item.text = format!("{}{}{}", first.text, item.before, item.text);
                item.before = first.before;
                joined = item.before == ", " && out.last().is_some_and(|i| i.text.starts_with('`'));
            }
        }
        out.push(item);
    }
    for item in &mut out {
        item.drop =
            item.names && mentions(&item.text, unused) && !names_a_used_one(&item.text, unused);
    }
    out
}

/// A clause that says why, when or how about the one in front of it.
fn explains(piece: &str) -> bool {
    let first = piece.split_whitespace().next().unwrap_or_default();
    [
        "because", "which", "where", "when", "whose", "unless", "as", "read",
    ]
    .contains(&first)
        || piece.split_whitespace().nth(1) == Some("if")
}

/// "middleware file (...)" of "a Next.js proxy or middleware file (...)".
fn is_a_word_or_two(piece: &str) -> bool {
    piece
        .split(" (")
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .count()
        <= 2
}

/// Words that name a thing and are no clause of a sentence.
fn is_short(piece: &str) -> bool {
    let words = piece.split_whitespace().count();
    (piece.contains('`') && words <= 6) || words <= 3
}

fn names_a_used_one(text: &str, unused: &[&str]) -> bool {
    NAMES
        .iter()
        .any(|n| !unused.contains(&n.written) && first_mention(text, n.written).is_some())
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `text` for a place that is no code: "change the code at BILLING_NOTES.md to read it from there"
/// makes no sense for a page of notes, and a settings file is not "the code at" anything.
fn for_the_kind_of_file(path: &str, text: &str) -> String {
    let what = match kind_of(path) {
        Kind::Code => return text.to_string(),
        Kind::Text => "a text file",
        Kind::Values => "a file of settings",
        Kind::Settings => return text.replace(&format!("the code at {path}"), path),
    };
    sentences_with_paragraphs(text, |sentence| {
        if !sentence.contains(path) {
            return sentence.to_string();
        }
        if sentence.contains("read it from there") {
            return format!(
                "Take the value out of {path}, which is {what} and no code. The code that uses the \
                 value reads it from its new place."
            );
        }
        sentence
            .replace(
                &format!("the code at {path}"),
                &format!("the text at {path}"),
            )
            .replace(
                &format!("the code in {path}"),
                &format!("the text in {path}"),
            )
    })
}

fn sentences_with_paragraphs(text: &str, each: impl Fn(&str) -> String) -> String {
    text.split("\n\n")
        .map(|p| {
            sentences(p)
                .into_iter()
                .map(&each)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

enum Kind {
    Code,
    /// Written for people.
    Text,
    /// Names and values and nothing else (`.env`).
    Values,
    /// A settings file, which can read a value from elsewhere.
    Settings,
}

fn kind_of(path: &str) -> Kind {
    let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if file == ".env" || file.starts_with(".env.") || file.ends_with(".env") {
        return Kind::Values;
    }
    match file.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "md" | "mdx" | "markdown" | "txt" | "rst" | "adoc" | "log" | "csv" => Kind::Text,
        "json" | "yml" | "yaml" | "toml" | "ini" | "cfg" | "conf" | "properties" | "xml" => {
            Kind::Settings
        }
        "" if ["readme", "license", "changelog", "notes", "todo"].contains(&file.as_str()) => {
            Kind::Text
        }
        _ => Kind::Code,
    }
}
