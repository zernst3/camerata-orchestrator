//! Events of the components of Vue and Svelte: `$emit("saved")` in `Dialog.vue`, and
//! `<Dialog @saved="...">` somewhere else.
//!
//! A component may tell more than anybody listens to. But who listens to an event that the
//! component never sends waits for nothing. The files are read as text, because a tag is no code.

mod files;
mod sends;
mod text;

use std::collections::{BTreeSet, HashMap};

use super::page_events::is_of_the_browser;
use super::{is_installed, Source};
use crate::client_server::Place;
use crate::extract::paths::is_test_path;
use crate::message_ends::fields::Body;
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::Pattern;
use files::{imports, words, Files, Found};
use sends::Component;
use text::{after_braces, after_quote, blank, first_text, places_of, without, without_comments};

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
    /// Whether all its code stands here and was understood.
    is_whole: bool,
    /// `<script setup>`
    is_setup: bool,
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
    if files.is_empty() {
        return;
    }
    let ours = source.files.iter().filter(|(path, _)| !is_installed(path));
    let known = Files::new(ours.map(|(path, text)| (path.as_str(), text.as_str())));
    let all: HashMap<&str, Component> = files
        .iter()
        .map(|f| (f.path, f.component(&known)))
        .collect();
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
    // `@saved` and a value `onSaved` are one thing in Vue.
    let is_a_value = |path: &str, event: &str| {
        let name = words(event);
        let (first, rest) = name.split_at(name.chars().next().map_or(0, char::len_utf8));
        let name = format!("on{}{rest}", first.to_uppercase());
        let is_there = |file: &&File<'_>| !places_of(&file.code, &name).is_empty();
        of_path
            .get(path)
            .is_some_and(|file| is_there(file) || known.has_handler(file, &name))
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
            let (path, is_shown) = match known.of_tag(file, tag.name) {
                Found::One(path) => (path, true),
                Found::Elsewhere => continue,
                Found::Unclear => (tag.name, false),
            };
            for (event, at) in events {
                let name = file.event(event);
                let mut found = end(Side::Receives, path, name, (file, *at));
                if !is_shown {
                    found.other_end = OtherEnd::Outside(WHICH);
                } else if file.kind == Kind::Vue && is_a_value(path, event) {
                    found.other_end = OtherEnd::NotNeeded;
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
        let mut left = vec![path];
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        while let Some(at) = left.pop() {
            if !seen.insert(at) {
                continue;
            }
            let Some((file, component)) = of_path.get(at).zip(all.get(at)) else {
                continue;
            };
            for (name, place) in &component.sends {
                let mut found = end(Side::Sends, path, file.event(name), (file, *place));
                found.other_end = OtherEnd::NotNeeded;
                lists.ends.push(found);
            }
            let mut open = component.open;
            for root in &component.roots {
                match known.of_tag(file, root) {
                    Found::One(inner) if seen.len() < MAX_WRAPPERS => left.push(inner),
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
        let (mut is_whole, mut is_setup) = (true, false);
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
            if is_code {
                let head = &text[start..after];
                let (read, is_read) = without_comments(&text[after..end]);
                // `<script src="./dialog.js">`
                is_whole &= is_read && !head.contains(" src=");
                is_setup |= head.contains(" setup");
                code += &read;
            } else {
                code += &blank(&text[after..end]);
            }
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
                let name = &name[..tag_len(name)];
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
            is_whole,
            is_setup,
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
