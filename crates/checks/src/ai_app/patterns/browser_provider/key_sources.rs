//! Reads a key whole: every operand of it, every name in it and every place where the file sets
//! that name.

use std::ops::Range;

use super::super::code::{is_ident_char, statement_end, CodeView};
use super::key_origin::without_scheme;
use super::shapes::{top_level, trimmed, without_trailing_cast};
use super::{closing, value_end};

/// React hooks whose first argument is the value they give back (or a function that makes it).
const VALUE_HOOKS: &[&str] = &["useState", "useRef", "useMemo"];

/// Calls without an argument that give the same value again.
const PASSING_CALLS: &[&str] = &["json", "text", "toString", "trim"];

/// The calls that bring a value into the page.
const GETTERS: &[&str] = &["fetch(", "localStorage.getItem(", "sessionStorage.getItem("];

/// Reads values that come from outside the file: a parameter of a function that the file only
/// exports, what a visitor typed or the browser keeps for them, and the response of a server. A
/// name is one of these only when every place that sets it is.
pub(super) struct KeyReader<'v, 'a> {
    view: &'v CodeView<'a>,
    /// The names that are read already or right now.
    seen: Vec<String>,
}

/// What the file does with a name at one place.
enum Place {
    Use,
    /// A parameter of a function that the file only exports, or a variable without a value.
    Outside,
    /// A parameter of any other function.
    Handed,
    Set(Range<usize>),
    /// `const [name, setter] = useState(value)`.
    State(Range<usize>, String),
    Unread,
}

impl<'v, 'a> KeyReader<'v, 'a> {
    pub(super) fn new(view: &'v CodeView<'a>) -> Self {
        let seen = Vec::new();
        KeyReader { view, seen }
    }

    /// Whether `value` is read whole, and each side of its `||`, `??` and `+` comes from outside
    /// or is empty.
    pub(super) fn reads(&mut self, value: Range<usize>) -> bool {
        if let Some(initial) = hook_value(self.view, value.clone()) {
            return self.reads(initial);
        }
        let mut start = value.start;
        let mut operands = Vec::new();
        for (at, _) in top_level(self.view, value.clone()) {
            let rest = &self.view.code[at..value.end];
            let operator = ["||", "??", "+"].iter().find(|op| rest.starts_with(**op));
            if let Some(operator) = operator.filter(|_| at >= start) {
                operands.push(start..at);
                start = at + operator.len();
            }
        }
        operands.push(start..value.end);
        operands.into_iter().all(|operand| self.reads_one(operand))
    }

    fn reads_one(&mut self, operand: Range<usize>) -> bool {
        let view = self.view;
        let code = trimmed(view, operand.clone());
        let code = without_trailing_cast(view, code.clone()).unwrap_or(code);
        let code = trimmed(view, code);
        let text = &view.code[code.clone()];
        let has_no_text = view
            .strings_in(operand)
            .all(|s| without_scheme(s.text.trim_matches('`')).is_empty());
        if ["", "null", "undefined"].contains(&text) {
            return has_no_text;
        }
        // One name in a template, with nothing but a scheme beside it.
        if let Some(inside) = text.strip_prefix("${") {
            return has_no_text
                && inside.find('}') == Some(inside.len() - 1)
                && self.reads_path(code.start + 2..code.end - 1);
        }
        self.reads_path(code)
    }

    /// `name.member`, `(value).member` or one of the [`GETTERS`], awaited or not.
    fn reads_path(&mut self, path: Range<usize>) -> bool {
        let view = self.view;
        let bytes = view.code.as_bytes();
        let mut path = trimmed(view, path);
        if view.code[path.clone()].starts_with("await ") {
            path = trimmed(view, path.start + "await ".len()..path.end);
        }
        let text = &view.code[path.clone()];
        let getter = GETTERS.iter().find(|getter| text.starts_with(**getter));
        if getter.is_some() || text.starts_with('(') {
            let open = path.start + getter.map_or(0, |getter| getter.len() - 1);
            let Some(close) = closing(bytes, open, b'(', b')') else {
                return false;
            };
            return self.passes(close + 1..path.end)
                && match getter {
                    Some(getter) => *getter == "fetch(" || self.storage_is_from_outside(),
                    None => self.reads(open + 1..close),
                };
        }
        let end = text.find(|c| !is_ident_char(c)).unwrap_or(text.len());
        let (name, steps) = text.split_at(end);
        let typed = steps.strip_suffix(".trim()").unwrap_or(steps);
        self.passes(path.start + end..path.end)
            && if [".target.value", ".currentTarget.value"].contains(&typed) {
                self.is_an_event(name)
            } else {
                self.name_is_from_outside(name)
            }
    }

    /// Whether `steps` only read members and make [`PASSING_CALLS`].
    fn passes(&self, steps: Range<usize>) -> bool {
        let mut rest = self.view.code[steps].trim();
        while !rest.is_empty() {
            let Some(member) = rest.strip_prefix("?.").or_else(|| rest.strip_prefix('.')) else {
                return false;
            };
            let end = member.find(|c| !is_ident_char(c)).unwrap_or(member.len());
            rest = member[end..].trim_start();
            if let Some(after) = rest.strip_prefix("()") {
                if !PASSING_CALLS.contains(&&member[..end]) {
                    return false;
                }
                rest = after.trim_start();
            }
        }
        true
    }

    /// Whether everything that the file puts into the browser's storage comes from outside.
    fn storage_is_from_outside(&mut self) -> bool {
        // Already read, or being read right now.
        if !self.is_new("localStorage") {
            return true;
        }
        let code = self.view.code.as_str();
        ["localStorage", "sessionStorage"].iter().all(|storage| {
            self.view.word_offsets(storage).into_iter().all(|at| {
                let call = &code[at + storage.len()..];
                if let Some(arguments) = call.strip_prefix(".setItem(") {
                    let comma = value_end(code.as_bytes(), code.len() - arguments.len());
                    return code[comma..].starts_with(',')
                        && self.reads(comma + 1..value_end(code.as_bytes(), comma + 1));
                }
                [".getItem(", ".removeItem(", ".clear("]
                    .iter()
                    .any(|known| call.starts_with(known))
            })
        })
    }

    fn is_new(&mut self, name: &str) -> bool {
        let is_new = !self.seen.iter().any(|seen| seen == name);
        if is_new {
            self.seen.push(name.to_string());
        }
        is_new
    }

    /// Whether the file binds `name`, and every place that sets it or a member of it gives it a
    /// value from outside.
    fn name_is_from_outside(&mut self, name: &str) -> bool {
        if name.is_empty() || !self.is_new(name) {
            return !name.is_empty();
        }
        let mut is_bound = false;
        for at in self.view.word_offsets(name) {
            let is_read = match self.place(at, name) {
                Place::Use => continue,
                Place::Outside => true,
                Place::Set(value) => self.reads(value),
                Place::State(value, setter) => self.reads(value) && self.sets_from_outside(&setter),
                Place::Handed | Place::Unread => false,
            };
            if !is_read {
                return false;
            }
            is_bound = true;
        }
        is_bound
    }

    /// Whether the file knows `name` only as a parameter, such as that of an event handler.
    fn is_an_event(&self, name: &str) -> bool {
        self.view.word_offsets(name).into_iter().all(|at| {
            matches!(
                self.place(at, name),
                Place::Use | Place::Outside | Place::Handed
            )
        })
    }

    /// Whether every use of a state's `setter` gives it a value from outside: a call that is read,
    /// or a handler (`onChange={setKey}`).
    fn sets_from_outside(&mut self, setter: &str) -> bool {
        let code = self.view.code.as_str();
        let uses = (!setter.is_empty()).then(|| self.view.word_offsets(setter));
        uses.unwrap_or_default().into_iter().all(|at| {
            let open = at + setter.len();
            if code[open..].starts_with('(') {
                return self.reads(open + 1..value_end(code.as_bytes(), open + 1));
            }
            let handler = code[..at].strip_suffix("={").map(last_word);
            code[open..].trim_start().starts_with(']')
                || handler.is_some_and(|name| name.starts_with("on"))
        })
    }

    fn place(&self, at: usize, name: &str) -> Place {
        let code = self.view.code.as_str();
        let (before, end) = (code[..at].trim_end(), at + name.len());
        let after = code[end..].trim_start();
        if before.ends_with('.') && !before.ends_with("...") {
            return Place::Use;
        }
        match last_word(before) {
            "const" | "let" | "var" => return self.declared(end),
            "function" | "class" | "enum" | "as" => return Place::Unread,
            _ if is_imported(code, at) || before.ends_with("assign(") => return Place::Unread,
            // `for (name of values)` sets a variable from above.
            _ if before.ends_with("for (") && !after.starts_with('=') => return Place::Unread,
            _ => {}
        }
        if after.starts_with("=>") {
            return self.parameter(before);
        }
        // Climb through the brackets of a pattern: `{ name }`, `{ member: { name } }`.
        let mut bracket = opening_bracket(code.as_bytes(), at);
        let is_nested = |open: usize| {
            opening_bracket(code.as_bytes(), at) != Some(open)
                || !after.starts_with([',', '}', ']', ':'])
        };
        while let Some(open) = bracket {
            let head = code[..open].trim_end();
            let Some(close) = closing_bracket(code, open) else {
                return Place::Unread;
            };
            let is_declared = ["const", "let", "var"].contains(&last_word(head));
            let is_parameter = head.ends_with(['(', ',']) && self.list_head(open).is_some();
            let is_set = starts_with_equals(&code[close + 1..]);
            if is_declared || is_parameter || is_set {
                return if is_nested(open) {
                    Place::Unread
                } else if after.starts_with(':') {
                    Place::Use // the member's name, not the variable's
                } else if is_parameter {
                    self.entry(close + 1, open)
                } else {
                    self.taken_apart(open, close, at, end)
                };
            }
            if !head.ends_with([':', ',', '[', '{']) {
                break;
            }
            bracket = opening_bracket(code.as_bytes(), open);
        }
        let is_in_a_list = opening_bracket(code.as_bytes(), at).is_none();
        if before.ends_with(['(', ',']) && is_in_a_list && self.list_head(at).is_some() {
            return self.entry(end, at);
        }
        self.assigned(before, end)
    }

    /// `const name = value`, `let name: Type = value` or `let name;`.
    fn declared(&self, end: usize) -> Place {
        let code = self.view.code.as_str();
        let line = &code[end..statement_end(code.as_bytes(), end)];
        let rest = line.trim_start();
        match equals_in(line) {
            Some(equals) if rest.starts_with(['=', ':']) => self.set_to(end + equals + 1),
            None if rest.is_empty() || rest.starts_with(':') => Place::Outside,
            _ => Place::Unread,
        }
    }

    /// The statement that starts at `start`, unless it goes on in the next line.
    fn set_to(&self, start: usize) -> Place {
        let code = self.view.code.as_str();
        let end = statement_end(code.as_bytes(), start);
        let shown = code[start..end].trim_end();
        let ends_in_a_string = self
            .view
            .strings_in(start + shown.len()..end)
            .next()
            .is_some();
        let goes_on = (!ends_in_a_string && shown.ends_with(['|', '?', '&', '+', '=', ':', '.']))
            || code[end..]
                .trim_start()
                .starts_with(['.', '?', '|', '&', '+', '(', '[']);
        if goes_on {
            Place::Unread
        } else {
            Place::Set(start..end)
        }
    }

    /// `name = value` and `name.member = value`. A JSX attribute sets no variable.
    fn assigned(&self, before: &str, end: usize) -> Place {
        let code = self.view.code.as_str();
        let is_step = |c: char| is_ident_char(c) || matches!(c, '.' | '[' | ']');
        let steps = code[end..].find(|c| !is_step(c)).unwrap_or(0);
        let rest = code[end + steps..].trim_start();
        let in_a_tag = before.rfind('<').is_some_and(|tag| {
            let tag = &before[tag + 1..];
            tag.starts_with(char::is_alphabetic) && !tag.contains(';')
        });
        if in_a_tag && steps == 0 && code[end..].starts_with('=') {
            return Place::Use;
        }
        if ["+=", "||=", "??=", "&&="]
            .iter()
            .any(|op| rest.starts_with(op))
        {
            return Place::Unread;
        }
        if !starts_with_equals(rest) {
            return Place::Use;
        }
        if code[end..end + steps].contains('[') {
            return Place::Unread;
        }
        self.set_to(code.len() - rest.len() + 1)
    }

    /// `const { name } = value`, `const { member: name } = value` and `const [name, set] = value`.
    fn taken_apart(&self, open: usize, close: usize, at: usize, end: usize) -> Place {
        let code = self.view.code.as_str();
        let rest = &code[close + 1..];
        let Some(equals) = equals_in(&rest[..statement_end(rest.as_bytes(), 0)]) else {
            return Place::Unread;
        };
        let set = self.set_to(close + 1 + equals + 1);
        let Place::Set(value) = set else {
            return set;
        };
        if code.as_bytes()[open] == b'{' {
            return Place::Set(value);
        }
        let setter = code[end..close].trim_matches([',', ' ']);
        let is_state = code[open + 1..at].trim().is_empty()
            && setter.chars().all(is_ident_char)
            && hook_value(self.view, value.clone()).is_some();
        if is_state {
            Place::State(value, setter.to_string())
        } else {
            Place::Unread
        }
    }

    /// What stands before the parameter list that holds `at` directly, if it is one.
    fn list_head(&self, at: usize) -> Option<&'v str> {
        let code = self.view.code.as_str();
        let open = self.view.enclosing_paren(at)?;
        let after = code[self.view.closing_paren(open)? + 1..].trim_start();
        let head = code[..open].trim_end();
        let is_list = after.starts_with("=>")
            || after.starts_with('{')
            // A return type.
            || (after.starts_with(':')
                && after.find(['{', ';', '\n']).is_some_and(|end| {
                    after[end..].starts_with('{') || after[..end].contains("=>")
                }));
        (is_list && !["if", "for", "while", "switch", "with"].contains(&last_word(head)))
            .then_some(head)
    }

    /// The entry of a parameter list that holds `at` and whose name or pattern ends at `end`. A
    /// default value makes it unread.
    fn entry(&self, end: usize, at: usize) -> Place {
        let code = self.view.code.as_str();
        match self.list_head(at) {
            Some(head) if equals_in(&code[end..value_end(code.as_bytes(), end)]).is_none() => {
                self.parameter(head)
            }
            _ => Place::Unread,
        }
    }

    /// A parameter of the function that starts after `head`. It comes from outside when the file
    /// names the function nowhere but where it is made and exported.
    fn parameter(&self, head: &str) -> Place {
        let head = head.strip_suffix("async").unwrap_or(head).trim_end();
        let word = last_word(head);
        let is_declared = head[..head.len() - word.len()]
            .trim_end()
            .ends_with("function");
        let name = if word == "default" || head.ends_with("export default function") {
            return Place::Outside;
        } else if is_declared {
            word
        } else {
            let line = head.rfind([';', '\n']).map_or(head, |at| &head[at + 1..]);
            let line = line.trim_start();
            let line = line.strip_prefix("export ").unwrap_or(line);
            line.strip_prefix("const ")
                .filter(|_| head.ends_with('='))
                .and_then(|rest| rest.split(|c| !is_ident_char(c)).next())
                .unwrap_or("")
        };
        let code = self.view.code.as_str();
        let exports = ["export default", "export {"];
        let is_exported = |at: &usize| exports.iter().any(|e| code[..*at].trim_end().ends_with(e));
        let others = self.view.word_offsets(name);
        if !name.is_empty() && others.iter().filter(|at| !is_exported(at)).count() == 1 {
            Place::Outside
        } else {
            Place::Handed
        }
    }
}

/// What `useState(x)`, `useRef(x)` or `useMemo(() => x)` starts with, when `value` is such a call
/// and nothing else.
fn hook_value(view: &CodeView<'_>, value: Range<usize>) -> Option<Range<usize>> {
    let code = view.code.as_str();
    let value = trimmed(view, value);
    let text = &code[value.clone()];
    let text = text.strip_prefix("React.").unwrap_or(text);
    let rest = VALUE_HOOKS
        .iter()
        .find_map(|hook| text.strip_prefix(hook))?;
    if !rest.starts_with(['(', '<']) {
        return None;
    }
    let open = value.end - rest.len() + rest.find('(')?;
    if closing(code.as_bytes(), open, b'(', b')')? + 1 != value.end {
        return None;
    }
    let argument = open + 1..value_end(code.as_bytes(), open + 1);
    let makes = code[argument.clone()]
        .trim_start()
        .strip_prefix("()")
        .and_then(|rest| rest.trim_start().strip_prefix("=>"));
    Some(makes.map_or(argument.clone(), |body| {
        argument.end - body.len()..argument.end
    }))
}

fn last_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map_or(text.len(), |(at, _)| at);
    &text[start..]
}

/// Whether `at` stands between an `import` and its `from`.
fn is_imported(code: &str, at: usize) -> bool {
    code[..at].rfind("import ").is_some_and(|import| {
        let clause = &code[import..at];
        !clause.contains([';', '(', '=']) && !clause.contains(" from")
    })
}

/// `= value`, and no comparison or arrow.
fn starts_with_equals(text: &str) -> bool {
    let rest = text.trim_start().strip_prefix('=');
    rest.is_some_and(|rest| !rest.starts_with(['=', '>']))
}

/// The first `=` of `text` that sets something.
fn equals_in(text: &str) -> Option<usize> {
    text.match_indices('=')
        .map(|(at, _)| at)
        .find(|&at| starts_with_equals(&text[at..]) && !text[..at].ends_with(['=', '!', '<', '>']))
}

/// Where the brace or bracket opens that holds `at` directly.
fn opening_bracket(bytes: &[u8], at: usize) -> Option<usize> {
    let mut depth = 0usize;
    for i in (0..at).rev() {
        match bytes[i] {
            b')' | b']' | b'}' => depth += 1,
            b'[' | b'{' if depth == 0 => return Some(i),
            b'(' if depth == 0 => return None,
            b'(' | b'[' | b'{' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn closing_bracket(code: &str, open: usize) -> Option<usize> {
    match code.as_bytes()[open] {
        b'[' => closing(code.as_bytes(), open, b'[', b']'),
        _ => closing(code.as_bytes(), open, b'{', b'}'),
    }
}
