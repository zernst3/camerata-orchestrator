//! What a component sends.
//!
//! It is only certain not to send an event when all of it is read. Code that comes from another
//! file, a sender that is handed on and a part that is written in a way nobody knows here make it
//! open: it may send any event.

use std::collections::BTreeMap;

use super::files::Files;
use super::text::{after_braces, first_text, is_in_a_name, name_at, parts, places_of, texts_in};
use super::{is_component, tag_len, File, Kind};

/// What a file says of its events.
#[derive(Debug, Default)]
pub(super) struct Component {
    /// The names it sends, each with the place in the file.
    pub(super) sends: BTreeMap<String, usize>,
    /// Where it may send others.
    pub(super) open: Option<usize>,
    /// The tags that what nobody takes falls through to.
    pub(super) roots: Vec<String>,
}

/// What the code of something else adds, and what is handed on whole.
const HANDS_ON: &[&str] = &[
    "$listeners",
    "mixins",
    "Mixins",
    "getCurrentInstance",
    "$attrs",
    "useAttrs",
    "dispatchEvent",
    "$parent",
];

impl File<'_> {
    pub(super) fn component(&self, files: &Files<'_>) -> Component {
        let mut found = Component::default();
        if !self.is_whole || files.finds_itself(self) {
            found.open = Some(0);
        }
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
        let mut names = vec!["emit".to_string()];
        names.extend(given_name(code, "defineEmits").map(ToString::to_string));
        names.dedup();
        // `setup(props, c)`
        let setup = places_of(code, "setup").into_iter().find_map(|(at, rest)| {
            let is_first = rest.trim_start().starts_with('(');
            let from = at + "setup".len() + rest.find('(').filter(|_| is_first)?;
            let all = parts(&code[from + 1..after_braces(code, from)]);
            all.get(1).map(|context| name_at(context).to_string())
        });
        let context = setup.filter(|name| !name.is_empty());
        // `const { emit: tell } = c`, `useUpload(props, c)`
        if let Some(context) = context.as_deref() {
            let known = [".emit", ".attrs", ".slots", ".expose", ".refs"];
            let other = places_of(code, context).into_iter().find(|(at, rest)| {
                let is_known = known.iter().any(|sign| rest.starts_with(sign));
                !is_known && !in_parameters(&code[..*at])
            });
            found.open = found.open.or(other.map(|(at, _)| at));
        }
        let is_own = |before: &str| match before.strip_suffix('.') {
            None => true,
            Some(of) => context.as_ref().is_some_and(|context| {
                of.ends_with(context.as_str())
                    && !of[..of.len() - context.len()].ends_with(is_in_a_name)
            }),
        };
        for name in &names {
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
        for word in HANDS_ON {
            let mut all = places_of(code, word)
                .into_iter()
                .chain(places_of(markup, word));
            found.open = found.open.or(all.next().map(|(at, _)| at));
        }
        // The browser tells of these itself.
        for tag in ["<dialog", "<details"] {
            found.open = found.open.or(markup.find(tag));
        }
        if !self.is_setup {
            self.options(found);
        }
        if !code.contains("inheritAttrs: false") {
            self.roots(found);
        }
    }

    /// `export default { ... }`, `defineComponent({ ... })` and `class Box extends Vue { ... }`.
    fn options(&self, found: &mut Component) {
        const AROUND: &[&str] = &[
            "defineComponent(",
            "Vue.extend(",
            "defineNuxtComponent(",
            "",
        ];
        let code = self.code.as_str();
        let Some((at, rest)) = places_of(code, "export default").into_iter().next() else {
            // Markup alone sends nothing of its own.
            if !code.trim().is_empty() {
                found.open = found.open.or(Some(0));
            }
            return;
        };
        let start = code.len() - rest.len();
        if rest.trim_start().starts_with("class ") || code[..at].contains("@Component") {
            return self.class(rest, found);
        }
        let object = AROUND.iter().find_map(|around| {
            let inside = rest.trim_start().strip_prefix(around)?.trim_start();
            inside.starts_with('{').then(|| code.len() - inside.len())
        });
        let Some(object) = object else {
            found.open = found.open.or(Some(start));
            return;
        };
        let is_foreign = |inside: &str| {
            parts(inside).into_iter().any(|part| {
                // `...mapActions(["load"])` brings no events.
                let is_map = part.strip_prefix("...map").is_some_and(|rest| {
                    rest.starts_with(|c: char| c.is_ascii_uppercase()) && rest.contains('(')
                });
                part.starts_with("...") && !is_map
            })
        };
        let inside = &code[object + 1..after_braces(code, object)];
        let is_open = is_foreign(inside)
            || parts(inside).into_iter().any(|part| {
                let name = name_at(part);
                let value = part[name.len()..].trim_start();
                let value = value.strip_prefix(':').map(str::trim_start);
                match name {
                    // They hold values, and no code that runs with the component.
                    "name" | "props" | "components" | "directives" | "emits" | "data"
                    | "inheritAttrs" | "filters" | "i18n" | "inject" | "provide" | "store"
                    | "router" | "model" | "layout" | "head" | "middleware" => false,
                    "extends" | "render" => true,
                    "methods" | "computed" | "watch" => match value {
                        Some(value) if value.starts_with('{') => {
                            name == "methods" && is_foreign(&value[1..])
                        }
                        _ => true,
                    },
                    // `setup,` and `created: load`
                    _ => match value {
                        Some(value) => {
                            let of = name_at(value);
                            !of.is_empty() && !matches!(of, "function" | "async")
                        }
                        None => part.len() == name.len(),
                    },
                }
            });
        if is_open {
            found.open = found.open.or(Some(object));
        }
        // `save(this)`: a function of another file has the whole component.
        let given = code.match_indices("this").find(|(at, _)| {
            let after = code[at + 4..].trim_start();
            let before = code[..*at].trim_end();
            let is_whole = before.ends_with(['(', ',']) && after.starts_with([')', ',']);
            let is_own = [".bind(", ".call(", ".apply("]
                .iter()
                .any(|b| before.ends_with(b));
            is_whole && !is_own
        });
        found.open = found.open.or(given.map(|(at, _)| at));
    }

    fn class(&self, rest: &str, found: &mut Component) {
        let code = self.code.as_str();
        let head = rest.split('{').next().unwrap_or_default();
        let of = head.split_once("extends").map(|(_, of)| of.trim());
        if of != Some("Vue") {
            found.open = found.open.or(Some(code.len() - rest.len()));
        }
        // `@Emit("saved") save()`, and `@Emit() saved()`
        for (at, rest) in places_of(code, "Emit") {
            if !code[..at].ends_with('@') {
                continue;
            }
            let named = rest.strip_prefix('(').map(str::trim_start);
            match named.and_then(first_text) {
                Some((name, _)) => {
                    found.sends.entry(name.to_string()).or_insert(at);
                }
                None if named.is_some_and(|rest| rest.starts_with(')')) => {
                    let after = rest[rest.find(')').map_or(0, |n| n + 1)..].trim_start();
                    let skip = ["private ", "public ", "protected ", "async "];
                    let mut after = after;
                    while let Some(rest) = skip.iter().find_map(|word| after.strip_prefix(word)) {
                        after = rest.trim_start();
                    }
                    let name = name_at(after);
                    if name.is_empty() {
                        found.open = found.open.or(Some(at));
                    } else {
                        found.sends.entry(name.to_string()).or_insert(at);
                    }
                }
                None => found.open = found.open.or(Some(at)),
            }
        }
    }

    fn of_svelte(&self, found: &mut Component) {
        let code = self.code.as_str();
        match given_name(code, "createEventDispatcher") {
            Some(name) => {
                for text in [code, self.markup.as_str()] {
                    found.calls_of(name, text, |before| !before.ends_with('.'));
                }
            }
            None => found.open = found.open.or(code.find("createEventDispatcher(")),
        }
        for sign in ["createBubbler", "$$legacy", "$$.", "forwardEvents"] {
            found.open = found.open.or(code.find(sign));
        }
        // `use:forward` may send what it wants. A function in the file itself is read.
        for (at, rest) in places_of(&self.markup, "use:") {
            let name = name_at(rest);
            let is_own = code.contains(&format!("function {name}("));
            if !is_own && !name.to_lowercase().contains("tooltip") {
                found.open = found.open.or(Some(at));
            }
        }
        // `on:click` without a value hands the event on.
        for (at, rest) in places_of(&self.markup, "on:") {
            let name = &rest[..tag_len(rest)];
            let after = rest[name.len()..]
                .trim_start_matches(|c: char| c == '|' || c.is_ascii_alphabetic());
            if !name.is_empty() && !after.starts_with('=') {
                found.sends.entry(name.to_string()).or_insert(at);
            }
        }
    }

    // ── the outermost tags ───────────────────────────────────────────────────

    /// The outermost tags of the markup that are components themselves. There can be several:
    /// `v-if` and `v-else`.
    fn roots(&self, found: &mut Component) {
        const VOID: &[&str] = &[
            "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source",
            "track", "wbr",
        ];
        // What stands in these is the outermost tag.
        const THROUGH: &[&str] = &[
            "template",
            "transition",
            "keep-alive",
            "suspense",
            "teleport",
            "keepalive",
        ];
        let Some(start) = self.markup.find("<template") else {
            // A function draws it.
            found.open = found.open.or(Some(0));
            return;
        };
        let Some(after) = self.markup[start..].find('>').map(|n| start + n + 1) else {
            return;
        };
        let text = self.markup.as_str();
        if self.is_pug() {
            let lines = text[after..].lines().filter(|line| !line.trim().is_empty());
            let deep = |line: &str| line.len() - line.trim_start().len();
            let least = lines.clone().map(deep).min().unwrap_or(0);
            for line in lines.filter(|line| deep(line) == least) {
                let name = &line.trim_start()[..tag_len(line.trim_start())];
                if name == "component" || THROUGH.contains(&name.to_lowercase().as_str()) {
                    found.open = found.open.or(Some(after));
                } else if is_component(name) {
                    found.roots.push(name.to_string());
                }
            }
            return;
        }
        let mut open: Vec<&str> = Vec::new();
        let mut at = after;
        while let Some(next) = text[at..].find('<').map(|n| at + n + 1) {
            let is_end = text[next..].starts_with('/');
            let from = next + usize::from(is_end);
            let name = &text[from..from + tag_len(&text[from..])];
            at = from + name.len();
            if name.is_empty() {
                continue;
            }
            let lower = name.to_lowercase();
            if is_end {
                match open.iter().rposition(|of| *of == name) {
                    Some(of) => open.truncate(of),
                    // The end of the whole markup.
                    None => break,
                }
                continue;
            }
            let (_, end) = self.events(at, '>');
            let is_closed = text[..end].ends_with('/') || VOID.contains(&lower.as_str());
            at = end;
            let is_outermost = open
                .iter()
                .all(|of| THROUGH.contains(&of.to_lowercase().as_str()));
            if is_outermost && !THROUGH.contains(&lower.as_str()) {
                if lower == "component" {
                    found.open = found.open.or(Some(next));
                } else if is_component(name) {
                    found.roots.push(name.to_string());
                }
            }
            if !is_closed {
                open.push(name);
            }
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
                    || rest.starts_with(':') && !in_parameters(before)
                    || !rest.starts_with(':')
                        && before.trim_end().ends_with(['{', ','])
                        && in_parameters(before);
                if !is_declared || rest.trim_start().starts_with("= inject") {
                    self.open = self.open.or(Some(at));
                }
                continue;
            };
            let first = parts(arguments).first().copied().unwrap_or_default();
            let texts = texts_in(first);
            match first_text(first) {
                Some((text, rest)) if rest.trim().is_empty() => {
                    self.sends.entry(text.to_string()).or_insert(at);
                }
                _ if first.contains('?') && !texts.is_empty() => {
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
    let start = before.rfind(|c: char| !is_in_a_name(c));
    let name = &before[start.map_or(0, |n| n + 1)..];
    (!name.is_empty()).then_some(name)
}
