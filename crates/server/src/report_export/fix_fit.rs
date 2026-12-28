//! The general advice of a rule, cut to what the inspected repository uses.
//!
//! A rule's text speaks to every stack at once: "in Python use `hmac.compare_digest`, in Django
//! `constant_time_compare`". In the ticket of a TypeScript app that reads like a form nobody filled
//! in. [`Stack::fit`] leaves out what names a language or a framework this repository does not use:
//! the item of a list, the part in brackets, and a whole sentence only when each part of it is about
//! such a name. A sentence that says something else too stays as it is, for a foreign example too
//! many does less harm than a warning too few. The rule texts themselves are frozen, so this happens
//! when the text is printed.
//!
//! What a repository uses comes from the engine's own detection ([`crate::onboard::RepoStack`]).
//! What the detection can miss is read from the row: a name in its text, its code or its path is in
//! use. A repository it detected nothing for gets the text as it is, and a name this module does not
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
    /// It is a function or a class, which the texts write as code.
    is_code: bool,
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
    Name {
        written,
        used_with,
        is_code: false,
    }
}

/// A piece of code that only one library or language has.
const fn code(written: &'static str, used_with: &'static [&'static str]) -> Name {
    Name {
        is_code: true,
        ..name(written, used_with)
    }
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
    name("Supabase", &["Supabase"]),
    code("joinedload", &["SQLAlchemy"]),
    code("selectinload", &["SQLAlchemy"]),
    code("select_related", &["Django"]),
    code("prefetch_related", &["Django"]),
    code("logging.getLogger", PYTHON),
    code("logger.exception", PYTHON),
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
    let text = super::kind_of_file::for_the_kind_of_file(&f.path, text);
    match f.captures.get(STACK_CAPTURE) {
        Some(labels) => {
            let mut stack = Stack::of(labels.split('\n'));
            stack.labels.extend(names_in_the_row(f).map(str::to_string));
            stack.fit(rule, &text)
        }
        None => text,
    }
}

/// The names that stand in the row's own text, code or path. In code and in a path a name is often
/// written small (`from django.db import models`).
fn names_in_the_row(f: &Finding) -> impl Iterator<Item = &'static str> + '_ {
    let code = format!("{}\n{}", f.snippet, f.path).to_lowercase();
    let is_in_code = move |n: &Name| {
        let small = n.written.to_lowercase();
        // "go" is a word of many names.
        small != "go"
            && code.match_indices(&small).any(|(at, _)| {
                let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                !letter(code[..at].chars().next_back())
                    && !letter(code[at + small.len()..].chars().next())
            })
    };
    NAMES
        .iter()
        .filter(move |n| mentions(&f.detail, &[n]) || is_in_code(n))
        .map(|n| n.written)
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
            .chain([&n.written])
            .any(|label| self.labels.iter().any(|l| l == label) || in_the_rule(label))
    }

    /// `text` without what is only for a language or a framework this repository does not use.
    /// When nothing else is left the text stays whole: some advice is better than none.
    pub(crate) fn fit(&self, rule: &str, text: &str) -> String {
        let unused: Vec<&Name> = NAMES
            .iter()
            .filter(|n| text.contains(n.written) && !self.uses(n, rule))
            .collect();
        if self.labels.is_empty() || unused.is_empty() {
            return text.to_string();
        }
        let paragraphs: Vec<String> = text
            .split("\n\n")
            .map(|paragraph| fit_paragraph(paragraph, &unused))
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
        .filter(|n| !stack.uses(n, rule) && mentions(text, &[n]))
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
pub(super) fn sentences(text: &str) -> Vec<&str> {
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
fn mentions(text: &str, names: &[&Name]) -> bool {
    names.iter().any(|name| first_mention(text, name).is_some())
}

fn first_mention(text: &str, n: &Name) -> Option<usize> {
    let name = n.written;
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
        whole(before) && ends && is_the_language && !is_a_verb && spans[at] == n.is_code
    })
}

/// Whether a name of this module stands in `text`.
fn any_mention(text: &str) -> bool {
    NAMES.iter().any(|n| first_mention(text, n).is_some())
}

/// How a sentence begins that speaks of what the ones before it left out.
const THE_OTHERS: &str = "In the other libraries ";

fn fit_paragraph(paragraph: &str, unused: &[&Name]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut left_out = false;
    for sentence in sentences(paragraph) {
        match fit_sentence(sentence, unused) {
            // With all of the others gone, it speaks of the one that is left.
            Some(kept) if left_out && kept.starts_with(THE_OTHERS) => {
                let named = out.iter().any(|s| mentions(s, unused));
                let from = if named { 0 } else { THE_OTHERS.len() };
                out.push(capital(&kept[from..]));
            }
            Some(kept) => out.push(kept),
            None => left_out = true,
        }
    }
    out.join(" ")
}

/// `sentence` without what is only for one of `unused`; `None` when each part of it is. One that
/// can't be cut and says something else too stays whole.
fn fit_sentence(sentence: &str, unused: &[&Name]) -> Option<String> {
    if !mentions(sentence, unused) {
        return Some(sentence.to_string());
    }
    cut_sentence(sentence, unused)
        .or_else(|| (!is_only_for(sentence, unused)).then(|| sentence.to_string()))
}

/// Whether each part of `sentence` is about something unused. What stands before a colon speaks
/// for the list after it.
fn is_only_for(sentence: &str, unused: &[&Name]) -> bool {
    let top = at_top_level(sentence);
    let colon = sentence.match_indices(": ").find(|(at, _)| top[*at]);
    let lead = colon.map_or(sentence, |(at, _)| &sentence[..at]);
    items(lead, unused, false).iter().all(|i| i.drop)
}

/// `sentence` with the parts gone that are only for one of `unused`, when a sentence is left.
fn cut_sentence(sentence: &str, unused: &[&Name]) -> Option<String> {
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
fn without_asides(text: &str, unused: &[&Name]) -> String {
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
/// a list (after a colon or in brackets); otherwise it is a sentence, which has to stay one, or
/// `None`.
fn fit_list(text: &str, unused: &[&Name], is_list: bool) -> Option<String> {
    let items = items(text, unused, is_list);
    if items.iter().all(|i| !i.drop) {
        return Some(text.to_string());
    }
    let first_kept = items.iter().position(|i| !i.drop)?;
    if !is_list {
        // "In Django use `a`, in Flask use `b`" is a sentence without its beginning. Any other
        // sentence can lose only what is said on the way.
        let is_a_sentence = if first_kept > 0 {
            stands_alone(&items[first_kept])
        } else {
            let mut dropped = items.iter().filter(|i| i.drop);
            dropped.all(|i| is_an_aside(&i.text, unused))
        };
        if !is_a_sentence {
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
fn is_an_aside(clause: &str, unused: &[&Name]) -> bool {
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

/// Whether an item is a sentence of its own: "in Django use ...", and not "in Django `defer`" or
/// "with Django the names of ...", whose verb is in the item before it.
fn stands_alone(item: &Item) -> bool {
    let words: Vec<&str> = item.text.split_whitespace().take(3).collect();
    let [lead, _, verb] = words[..] else {
        return false;
    };
    starts_with_a_lead(&item.text)
        && !lead.eq_ignore_ascii_case("with")
        && verb.bytes().all(|b| b.is_ascii_lowercase())
        && !LEADS.contains(&verb)
        && !["a", "an", "the"].contains(&verb)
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
fn items<'t>(text: &'t str, unused: &[&Name], is_list: bool) -> Vec<Item<'t>> {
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

fn names_a_used_one(text: &str, unused: &[&Name]) -> bool {
    NAMES
        .iter()
        .any(|n| !unused.iter().any(|u| u.written == n.written) && first_mention(text, n).is_some())
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
