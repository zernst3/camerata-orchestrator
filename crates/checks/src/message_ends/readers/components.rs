//! Events of the components of Vue and Svelte: `$emit("saved")` in `Dialog.vue`, and
//! `<Dialog @saved="...">` somewhere else.
//!
//! A component may tell more than anybody listens to. But who listens to an event that the
//! component never sends waits for nothing. The files are read as text, because a tag is no code.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::page_events::is_of_the_browser;
use super::{is_installed, Source};
use crate::client_server::Place;
use crate::extract::paths::is_test_path;
use crate::message_ends::fields::Body;
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::Pattern;

pub(super) const ROAD: Road = Road {
    name: "Events of components",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};

/// Components in components that hand an event on.
const MAX_WRAPPERS: usize = 5;
const WHICH: &str = "the code does not show which component this is";
const HANDS_ON: &str = "the component also sends events that its code does not show";

const BUBBLES: &str =
    "the component doesn't send this event itself, and an element in it may send the browser's";

/// Events that a browser also sends from the elements in a component, and that Vue gives to who
/// listens to the component.
const OF_BOTH: &[&str] = &["change", "input", "select", "submit", "reset", "scroll"];
/// A browser sends these too, but not from what a component mostly holds.
const RARE: &[&str] = &[
    "cancel",
    "cancelled",
    "checked",
    "close",
    "closing",
    "command",
    "complete",
    "connect",
    "disconnect",
    "end",
    "enter",
    "fail",
    "finish",
    "interest",
    "leave",
    "loading",
    "message",
    "navigate",
    "open",
    "progress",
    "result",
    "show",
    "start",
    "stop",
    "success",
    "sync",
    "toggle",
    "zoom",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Vue,
    Svelte,
}

/// What a file says of its events.
#[derive(Debug, Default)]
struct Component {
    /// The names it sends, each with the place in the file.
    sends: BTreeMap<String, usize>,
    /// Where it may send others.
    open: Option<usize>,
    /// The tag that what nobody takes falls through to.
    root: Option<String>,
}

/// One tag that stands for a component, with the events it listens to.
struct Tag<'t> {
    name: &'t str,
    events: Vec<(&'t str, usize)>,
}

struct File<'t> {
    kind: Kind,
    path: &'t str,
    text: &'t str,
    code: String,
    markup: String,
    imports: Vec<(String, String)>,
}

/// Which file a tag stands for.
enum Found<'t> {
    One(&'t str),
    /// It is no file of the repository.
    Elsewhere,
    Unclear,
}

pub(super) fn read(sources: &[Source<'_>], lists: &mut Lists) {
    for source in sources {
        read_one(source, sources.len() > 1, lists);
    }
}

fn read_one(source: &Source<'_>, has_others: bool, lists: &mut Lists) {
    let files = source.files.iter().filter_map(|(path, text)| {
        let kind = match path.rsplit_once('.')?.1 {
            "vue" => Kind::Vue,
            "svelte" => Kind::Svelte,
            _ => return None,
        };
        let is_ours = !is_installed(path) && !is_test_path(path);
        is_ours.then(|| File::new(kind, path, text))
    });
    let files: Vec<File<'_>> = files.collect();
    let mut by_name: HashMap<String, Vec<&str>> = HashMap::new();
    for file in &files {
        by_name
            .entry(words(stem(file.path)))
            .or_default()
            .push(file.path);
    }
    let all: HashMap<&str, Component> = files.iter().map(|f| (f.path, f.component())).collect();
    let of_path: HashMap<&str, &File<'_>> = files.iter().map(|f| (f.path, f)).collect();
    let channel = |path: &str| match has_others {
        true => Pattern::text(&format!("{} {path}", source.spec)),
        false => Pattern::text(path),
    };
    let end = |side, path: &str, name: Pattern, (file, at): (&File<'_>, usize)| End {
        side,
        road: ROAD,
        channel: channel(path),
        name,
        other_end: OtherEnd::InTheCode,
        handler: None,
        proven: true,
        not_shown: None,
        body: Body::NotShown,
        repo: source.spec.to_string(),
        place: file.place(at),
    };
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for file in &files {
        for tag in file.tags() {
            let events = tag
                .events
                .iter()
                .filter(|(event, _)| file.kind == Kind::Svelte || !is_only_of_the_browser(event));
            let events: Vec<_> = events.collect();
            if events.is_empty() {
                continue;
            }
            let (path, is_shown) = match file.stands_for(tag.name, &by_name) {
                Found::One(path) => (path, true),
                Found::Elsewhere => continue,
                Found::Unclear => (tag.name, false),
            };
            for (event, at) in events {
                let name = file.event(event);
                let mut found = end(Side::Receives, path, name, (file, *at));
                if !is_shown {
                    found.other_end = OtherEnd::Outside(WHICH);
                } else if file.kind == Kind::Vue && OF_BOTH.contains(event) {
                    found.other_end = OtherEnd::Outside(BUBBLES);
                }
                lists.ends.push(found);
            }
            used.extend(is_shown.then_some(path));
        }
    }
    // What a component sends that nobody uses with a listener is of no interest.
    for path in used {
        let mut at = Some(path);
        for _ in 0..MAX_WRAPPERS {
            let Some((file, component)) = at.and_then(|at| of_path.get(at).zip(all.get(at))) else {
                break;
            };
            for (name, place) in &component.sends {
                let name = file.event(name);
                let mut found = end(Side::Sends, path, name, (file, *place));
                found.other_end = OtherEnd::NotNeeded;
                lists.ends.push(found);
            }
            let mut open = component.open;
            at = None;
            if let Some(root) = &component.root {
                match file.stands_for(root, &by_name) {
                    Found::One(inner) if inner != file.path => at = Some(inner),
                    _ => open = open.or(Some(0)),
                }
            }
            if let Some(place) = open {
                let mut found = end(Side::Sends, path, Pattern::open(), (file, place));
                found.not_shown = Some(HANDS_ON);
                found.other_end = OtherEnd::NotNeeded;
                lists.ends.push(found);
            }
        }
    }
}

impl<'t> File<'t> {
    fn new(kind: Kind, path: &'t str, text: &'t str) -> Self {
        let mut code = String::with_capacity(text.len());
        let mut markup = String::with_capacity(text.len());
        let mut at = 0;
        // Both keep every place where it is.
        while at < text.len() {
            let next = ["<script", "<style"].iter().filter_map(|name| {
                let start = at + text[at..].find(name)?;
                let after = start + text[start..].find('>')? + 1;
                let close = format!("</{}", &name[1..]);
                let end = text[after..].find(&close).map_or(text.len(), |n| after + n);
                Some((start, after, end, *name == "<script"))
            });
            let Some((start, after, end, is_code)) = next.min() else {
                break;
            };
            markup += &text[at..start];
            markup += &blank(&text[start..end]);
            code += &blank(&text[at..after]);
            code += &match is_code {
                true => without_comments(&text[after..end]),
                false => blank(&text[after..end]),
            };
            at = end;
        }
        markup += &text[at..];
        code += &blank(&text[at..]);
        let markup = without(&markup, "<!--", "-->");
        let mut imports = imports(&code);
        // `{#await import("./Dialog.svelte") then { default: Dialog }}`
        for (_, rest) in places_of(&markup, "import") {
            let from = rest.strip_prefix('(').and_then(first_text);
            let name = from.and_then(|(_, rest)| rest.split_once("default:"));
            let Some(((from, _), (between, name))) = from.zip(name) else {
                continue;
            };
            if !between.contains('\n') {
                let name = name.trim_start();
                let name = &name[..name_len(name)];
                imports.push((name.to_string(), from.to_string()));
            }
        }
        File {
            kind,
            path,
            text,
            code,
            markup,
            imports,
        }
    }

    fn place(&self, at: usize) -> Place {
        let before = self.text.get(..at).unwrap_or_default();
        let line = u32::try_from(before.matches('\n').count() + 1).unwrap_or(u32::MAX);
        Place {
            file: self.path.to_string(),
            line,
            end_line: line,
        }
    }

    /// Vue takes `ownEvent` and `own-event` for one name.
    fn event(&self, name: &str) -> Pattern {
        match self.kind {
            Kind::Vue => Pattern::text(&words(name)),
            Kind::Svelte => Pattern::text(name),
        }
    }

    // ── what a component sends ───────────────────────────────────────────────

    fn component(&self) -> Component {
        let mut found = Component::default();
        match self.kind {
            Kind::Vue => self.of_vue(&mut found),
            Kind::Svelte => self.of_svelte(&mut found),
        }
        found
    }

    fn of_vue(&self, found: &mut Component) {
        let (code, markup) = (self.code.as_str(), self.markup.as_str());
        for text in [code, markup] {
            found.calls_of("$emit", text, |_| true);
        }
        let declared = given_name(code, "defineEmits");
        let has_emit = declared.is_some()
            || ["{ emit", "{emit", ", emit"]
                .iter()
                .any(|s| code.contains(s))
            || code.contains(".emit(");
        if has_emit {
            let name = declared.unwrap_or("emit");
            let is_own = |before: &str| {
                let of = before.strip_suffix('.');
                of.is_none_or(|of| of.ends_with("ctx") || of.ends_with("context"))
            };
            for text in [code, markup] {
                found.calls_of(name, text, is_own);
            }
        }
        for (at, rest) in places_of(code, "defineModel") {
            let rest = rest.strip_prefix('<').map_or(rest, |rest| {
                rest.split_once('(')
                    .map_or(rest, |(before, _)| &rest[before.len()..])
            });
            let name = rest.strip_prefix('(').and_then(first_text);
            let name = name.map_or("modelValue", |(name, _)| name);
            found.sends.entry(format!("update:{name}")).or_insert(at);
        }
        // What the code of something else adds, and what is handed on whole.
        let hands_on = [
            "$listeners",
            "mixins:",
            "extends:",
            "getCurrentInstance",
            "$attrs",
            "useAttrs",
        ];
        for word in hands_on {
            let at = code.find(word).or_else(|| markup.find(word));
            found.open = found.open.or(at);
        }
        // The browser tells of these itself.
        for tag in ["<dialog", "<details"] {
            found.open = found.open.or(markup.find(tag));
        }
        if !code.contains("inheritAttrs: false") {
            found.root = self.root();
        }
    }

    fn of_svelte(&self, found: &mut Component) {
        let code = self.code.as_str();
        if let Some(name) = given_name(code, "createEventDispatcher") {
            for text in [code, self.markup.as_str()] {
                found.calls_of(name, text, |before| !before.ends_with('.'));
            }
        } else if code.contains("createEventDispatcher(") {
            found.open = code.find("createEventDispatcher(");
        }
        if let Some(at) = code.find("createBubbler").or_else(|| code.find("$$legacy")) {
            found.open = found.open.or(Some(at));
        }
        // `on:click` without a value hands the event on.
        for (at, rest) in places_of(&self.markup, "on:") {
            let name = &rest[..name_len(rest)];
            let after = rest[name.len()..]
                .trim_start_matches(|c: char| c == '|' || c.is_ascii_alphabetic());
            if !name.is_empty() && !after.starts_with('=') {
                found.sends.entry(name.to_string()).or_insert(at);
            }
        }
    }

    /// The outermost tag of the markup, when it is a component itself.
    fn root(&self) -> Option<String> {
        let start = self.markup.find("<template")?;
        let after = start + self.markup[start..].find('>')? + 1;
        let rest = &self.markup[after..];
        if self.is_pug() {
            let name = rest.trim_start();
            let name = &name[..tag_len(name)];
            return is_component(name).then(|| name.to_string());
        }
        let rest = &rest[rest.find('<')? + 1..];
        let name = &rest[..tag_len(rest)];
        is_component(name).then(|| name.to_string())
    }

    fn is_pug(&self) -> bool {
        let start = self.markup.find("<template").unwrap_or(0);
        let head = self.markup[start..].split('>').next().unwrap_or_default();
        head.contains("pug")
    }

    // ── who listens ──────────────────────────────────────────────────────────

    fn tags(&self) -> Vec<Tag<'_>> {
        let mut found = Vec::new();
        let text = self.markup.as_str();
        let is_pug = self.kind == Kind::Vue && self.is_pug();
        let mut at = 0;
        while let Some(start) = match is_pug {
            // `Dialog(@saved="...")` at the start of a line.
            true => text[at..].find('\n').map(|n| {
                let rest = &text[at + n + 1..];
                at + n + 1 + (rest.len() - rest.trim_start_matches([' ', '\t']).len())
            }),
            false => text[at..].find('<').map(|n| at + n + 1),
        } {
            at = start;
            let name = &text[start..start + tag_len(&text[start..])];
            if !is_component(name) {
                continue;
            }
            let from = start + name.len();
            let open = match is_pug {
                true => match text[from..].find(['(', '\n']) {
                    Some(n) if text[from + n..].starts_with('(') => from + n + 1,
                    _ => continue,
                },
                false => from,
            };
            let close = if is_pug { ')' } else { '>' };
            let (events, end) = self.events(open, close);
            at = end.max(start);
            if !events.is_empty() {
                found.push(Tag { name, events });
            }
        }
        found
    }

    /// The events that a tag listens to, from the start of its attributes on.
    fn events(&self, from: usize, close: char) -> (Vec<(&str, usize)>, usize) {
        let text = self.markup.as_str();
        let mut found = Vec::new();
        let mut at = from;
        while let Some(c) = text[at..].chars().next() {
            if c == close {
                return (found, at);
            }
            match c {
                '"' | '\'' | '`' => at = after_quote(text, at),
                '{' => at = after_braces(text, at),
                c if c.is_whitespace() || matches!(c, ',' | '=' | '/') => at += 1,
                _ => {
                    let len = text[at..]
                        .find(|c: char| c.is_whitespace() || matches!(c, '=' | ',' | '>' | '{'))
                        .unwrap_or(text.len() - at);
                    let attribute = &text[at..at + len.max(1).min(text.len() - at)];
                    let attribute = attribute.trim_end_matches([')', '/']);
                    if let Some(name) = self.event_of(attribute) {
                        found.push((name, at));
                    }
                    at += attribute.len().max(c.len_utf8());
                }
            }
        }
        (found, at)
    }

    /// `saved` of `@saved.once`, `v-on:saved` and `on:saved|once`.
    fn event_of<'a>(&self, attribute: &'a str) -> Option<&'a str> {
        let name = match self.kind {
            Kind::Vue => attribute
                .strip_prefix('@')
                .or_else(|| attribute.strip_prefix("v-on:")),
            Kind::Svelte => attribute.strip_prefix("on:"),
        }?;
        if attribute.contains(".native") {
            return None;
        }
        let name = name.split(['.', '|']).next().unwrap_or(name);
        // `@[name]`, and what the framework tells of a component.
        let is_plain = !name.starts_with(['[', '(']) && !name.is_empty();
        let is_hook = name.starts_with("hook:") || name.starts_with("vue:");
        (is_plain && !is_hook && !name.starts_with("vnode")).then_some(name)
    }

    // ── which file it is ─────────────────────────────────────────────────────

    fn stands_for<'a>(&self, tag: &str, by_name: &HashMap<String, Vec<&'a str>>) -> Found<'a> {
        let wanted = words(tag);
        let known = |name: &str| by_name.get(name).cloned().unwrap_or_default();
        let imports = &self.imports;
        // `components: { Dialog: OwnDialog }`
        let another = self.code.find("components:").and_then(|at| {
            let block = &self.code[at..after_braces(&self.code, at + self.code[at..].find('{')?)];
            let mut parts = block
                .split(['{', ',', '}'])
                .filter_map(|p| p.split_once(':'));
            let part = parts.find(|(name, _)| {
                words(name.trim_matches([' ', '\n', '\t', '"', '\''])) == wanted
            })?;
            Some(words(part.1.trim()))
        });
        let import = imports.iter().find(|(name, _)| {
            let name = words(name);
            name == wanted || Some(&name) == another.as_ref()
        });
        let candidates = match import {
            Some((_, from)) => {
                let is_file = from.starts_with(['.', '@', '~', '#', '$', '/']);
                let name = from.rsplit('/').next().unwrap_or(from);
                let name = match stem(name) {
                    // A folder that gives all its components.
                    "index" | "" => wanted,
                    name => words(name),
                };
                let mut found = known(&name);
                if found.is_empty() {
                    return Found::Elsewhere;
                }
                if !is_file && !from.contains(['.', '/']) {
                    return Found::Elsewhere;
                }
                if let Some(exact) = beside(self.path, from) {
                    let is_it = |path: &&&str| {
                        let rest = path.strip_prefix(exact.as_str());
                        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '/']))
                    };
                    if let Some(one) = found.iter().find(is_it) {
                        return Found::One(one);
                    }
                }
                let folders = |path: &str| -> Vec<String> {
                    let parts = path.split('/').rev().skip(1);
                    let parts = parts.take_while(|part| !matches!(*part, "." | ".."));
                    parts.map(ToString::to_string).collect()
                };
                let wanted = folders(from);
                let near = |path: &str| {
                    let of = folders(path);
                    of.iter().zip(&wanted).take_while(|(a, b)| a == b).count()
                };
                let best = found.iter().map(|path| near(path)).max();
                found.retain(|path| Some(near(path)) == best);
                found
            }
            // Registered for the whole app, or by a tool that looks at the names of the files.
            None => known(&wanted),
        };
        match candidates.as_slice() {
            [] => Found::Elsewhere,
            [one] => Found::One(one),
            _ => Found::Unclear,
        }
    }
}

impl Component {
    /// Reads every `name("saved", ...)`. `is_own` looks at what stands before the name.
    fn calls_of(&mut self, name: &str, text: &str, is_own: impl Fn(&str) -> bool) {
        for (at, rest) in places_of(text, name) {
            let before = &text[..at];
            if !is_own(before) {
                continue;
            }
            // `emit?.("saved")`
            let call = rest.strip_prefix("?.").unwrap_or(rest);
            let Some(arguments) = call.strip_prefix('(') else {
                let line = before.rsplit('\n').next().unwrap_or(before);
                // `const emit = `, `setup(props, { emit })`, and a type.
                let is_declared = ["const ", "let ", "var "]
                    .iter()
                    .any(|word| line.trim_end().ends_with(word.trim_end()))
                    || line.contains("setup") && rest.trim_start().starts_with(['}', ','])
                    || rest.starts_with(':')
                    || before.trim_end().ends_with(['{', ',']) && in_parameters(before);
                if !is_declared {
                    self.open = self.open.or(Some(at));
                }
                continue;
            };
            let first = until_comma(arguments);
            let texts = texts_in(first);
            let is_choice = first.contains('?');
            match first_text(first.trim_start()) {
                Some((text, rest)) if rest.trim().is_empty() => {
                    self.sends.entry(text.to_string()).or_insert(at);
                }
                _ if is_choice && !texts.is_empty() => {
                    for text in texts {
                        self.sends.entry(text.to_string()).or_insert(at);
                    }
                }
                _ => self.open = self.open.or(Some(at)),
            }
        }
    }
}

/// Whether the text ends in the parameters of `setup(props, { ...`.
fn in_parameters(before: &str) -> bool {
    let start = before.rfind("setup").map(|at| &before[at..]);
    start.is_some_and(|rest| !rest.contains(')'))
}

/// `emit` of `const emit = defineEmits(...)`.
fn given_name<'a>(code: &'a str, function: &str) -> Option<&'a str> {
    let (at, _) = places_of(code, function)
        .into_iter()
        .find(|(at, _)| code[..*at].trim_end().ends_with('='))?;
    let before = code[..at].trim_end().strip_suffix('=')?.trim_end();
    let start = before.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'));
    let name = &before[start.map_or(0, |n| n + 1)..];
    (!name.is_empty()).then_some(name)
}

/// The path that `../Dialog.vue` stands for in the file at `path`.
fn beside(path: &str, from: &str) -> Option<String> {
    if !from.starts_with('.') {
        return None;
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    for part in from.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Every place of a word, with the text after it.
fn places_of<'a>(text: &'a str, word: &str) -> Vec<(usize, &'a str)> {
    let is_in = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let all = text.match_indices(word).filter(|(at, _)| {
        let before = text[..*at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        let ends = word.ends_with(':') || !after.is_some_and(is_in);
        ends && !before.is_some_and(|c| is_in(c) || word == "on:" && c == ':')
    });
    all.map(|(at, _)| (at, &text[at + word.len()..])).collect()
}

/// The name and the file of each import, also of one that waits: `() => import("./Dialog.vue")`.
fn imports(code: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (at, rest) in places_of(code, "import") {
        if let Some(rest) = rest.strip_prefix('(') {
            let Some((from, _)) = first_text(rest.trim_start()) else {
                continue;
            };
            let line = code[..at]
                .rsplit(['\n', ',', '{'])
                .next()
                .unwrap_or_default();
            let name = line.split(['=', ':']).next().unwrap_or_default();
            let name = name.split_whitespace().last().unwrap_or_default();
            found.push((name.to_string(), from.to_string()));
            continue;
        }
        let Some((names, from)) = rest.split_once("from") else {
            continue;
        };
        let Some((from, _)) = first_text(from.trim_start()) else {
            continue;
        };
        for name in names.split(['{', '}', ',']) {
            if let Some(name) = name.split_whitespace().last() {
                found.push((name.to_string(), from.to_string()));
            }
        }
    }
    found
}

/// The text between quotes at the start, and what follows it.
fn first_text(text: &str) -> Option<(&str, &str)> {
    let quote = text
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let (inside, rest) = text[1..].split_once(quote)?;
    (!inside.contains("${") && !inside.contains('\n')).then_some((inside, rest))
}

fn texts_in(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    // The question itself may hold texts too.
    let mut rest = text.split_once('?').map_or(text, |(_, rest)| rest);
    while let Some(at) = rest.find(['"', '\'', '`']) {
        let Some((inside, after)) = first_text(&rest[at..]) else {
            break;
        };
        found.push(inside);
        rest = after;
    }
    found
}

/// The first argument of a call.
fn until_comma(text: &str) -> &str {
    let mut depth = 0_i32;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        match c {
            '"' | '\'' | '`' => {
                at = after_quote(text, at);
                continue;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => break,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => break,
            _ => {}
        }
        at += c.len_utf8();
    }
    &text[..at]
}

fn after_quote(text: &str, at: usize) -> usize {
    let quote = text[at..].chars().next().unwrap_or('"');
    let rest = &text[at + 1..];
    rest.find(quote).map_or(text.len(), |n| at + n + 2)
}

fn after_braces(text: &str, from: usize) -> usize {
    let mut depth = 0_i32;
    for (n, c) in text[from..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return from + n + 1;
        }
    }
    text.len()
}

/// `click`: nobody expects a component of its own to send it.
fn is_only_of_the_browser(name: &str) -> bool {
    is_of_the_browser(name) && !OF_BOTH.contains(&name) && !RARE.contains(&name)
}

/// `Dialog`, `own-dialog`. What the frameworks bring themselves is none of the repository.
fn is_component(name: &str) -> bool {
    let is_own = name.starts_with(|c: char| c.is_ascii_uppercase())
        || name.contains('-') && name.starts_with(|c: char| c.is_ascii_lowercase());
    is_own && !name.contains([':', '.'])
}

fn tag_len(text: &str) -> usize {
    let is_in = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':');
    text.find(|c| !is_in(c)).unwrap_or(text.len())
}

fn name_len(text: &str) -> usize {
    let is_in = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':');
    text.find(|c| !is_in(c)).unwrap_or(text.len())
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.split_once('.').map_or(name, |(name, _)| name);
    if name != "index" && name != "Index" {
        return name;
    }
    // `Dialog/index.vue`
    let folder = path.rsplit('/').nth(1).unwrap_or(name);
    match folder {
        "." | ".." => name,
        folder => folder,
    }
}

/// `ownDialog`, `OwnDialog` and `own-dialog` are one name for the frameworks.
fn words(name: &str) -> String {
    let mut found = String::with_capacity(name.len());
    let mut is_start = false;
    for c in name.chars() {
        match c {
            '-' | '_' => is_start = !found.is_empty(),
            c if is_start => {
                found.extend(c.to_uppercase());
                is_start = false;
            }
            c if found.is_empty() => found.extend(c.to_lowercase()),
            c => found.push(c),
        }
    }
    found
}

/// The text as blanks, with every place where it was.
fn blank(text: &str) -> String {
    let all = text.bytes();
    all.map(|b| if b == b'\n' { '\n' } else { ' ' }).collect()
}

fn without(text: &str, from: &str, to: &str) -> String {
    let mut found = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(start) = text[at..].find(from).map(|n| at + n) {
        let end = text[start..]
            .find(to)
            .map_or(text.len(), |n| start + n + to.len());
        found += &text[at..start];
        found += &blank(&text[start..end]);
        at = end;
    }
    found += &text[at..];
    found
}

/// Code without comments. An address (`https://`) is none.
fn without_comments(code: &str) -> String {
    let code = without(code, "/*", "*/");
    let lines = code.split_inclusive('\n').map(|line| {
        let trimmed = line.trim_start();
        match trimmed.starts_with("//") {
            true => blank(line),
            false => match line.find(" // ") {
                Some(at) => format!("{}{}", &line[..at], blank(&line[at..])),
                None => line.to_string(),
            },
        }
    });
    lines.collect()
}
