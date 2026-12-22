//! Which value in a text can't come from outside (#1741): a fixed text, a constant, a number, a
//! time that the code made and, in Python, a name that only holds such values.

use super::receiver::{at_top_level, without_outer_brackets};
use super::text_forms::{self, Language};
use super::{extract_call_inner, split_top_level_args};

/// Calls whose result is a number, a time span or a fixed form, whatever goes in.
const HARMLESS_CALLS: &[&str] = &[
    "int",
    "float",
    "len",
    "round",
    "abs",
    "timedelta",
    "datetime.timedelta",
    "UUID",
    "uuid.UUID",
    "uuid4",
    "uuid.uuid4",
    "Integer",
    "Float",
    "Integer.parseInt",
    "Integer.valueOf",
    "Long.parseLong",
    "Long.valueOf",
    "UUID.fromString",
    "UUID.randomUUID",
];

/// Calls that hand on what goes in.
const HANDING_ON: &[&str] = &[
    "str",
    "list",
    "tuple",
    "set",
    "sorted",
    "min",
    "max",
    "String.valueOf",
];

/// The start of an expression for the time now.
const NOW: &[&str] = &[
    "datetime.now(",
    "datetime.utcnow(",
    "datetime.today(",
    "datetime.datetime.now(",
    "datetime.datetime.utcnow(",
    "date.today(",
    "datetime.date.today(",
    "timezone.now(",
    "time.time(",
    "Time.now",
    "Time.current",
    "Date.today",
    "Instant.now(",
    "LocalDate.now(",
    "LocalDateTime.now(",
    "System.currentTimeMillis(",
];

/// How often a name is followed to another one.
const MOST_STEPS: usize = 8;

/// Where an expression stands.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) lines: &'a [String],
    pub(super) line: usize,
    pub(super) language: Language,
}

impl Place<'_> {
    pub(super) fn is_known(&self, e: &str) -> bool {
        self.known(e, &[], MOST_STEPS)
    }

    /// `numbers` are the names that a loop counts with.
    fn known(&self, e: &str, numbers: &[String], steps: usize) -> bool {
        let e = e.trim();
        if e.is_empty() || steps == 0 {
            return false;
        }
        let known = |part: &str| self.known(part, numbers, steps - 1);
        if let Some(inner) = without_outer_brackets(e) {
            return known(inner);
        }
        if let Some(inner) = in_list(e) {
            return inner.trim().is_empty() || known(inner);
        }
        if let Some((item, loop_part)) = split_once(e, " for ") {
            return self.known_loop(item, loop_part, numbers, steps);
        }
        let parts = split_top_level_args(e);
        if parts.len() > 1 {
            return parts.iter().all(|part| part.is_empty() || known(part));
        }
        if self.language == Language::Python {
            if let Some((yes, rest)) = split_once(e, " if ") {
                return split_once(rest, " else ").is_some_and(|(_, no)| known(yes) && known(no));
            }
            if let Some((first, second)) = split_once(e, " or ") {
                return known(first) && known(second);
            }
        }
        if let Some(text) = text_forms::read(e, self.language) {
            return text.values.iter().all(|value| known(value));
        }
        for sign in ["*", "-", "/"] {
            if let Some((first, second)) = split_once(e, sign) {
                return known(second) && (known(first) || first.trim().is_empty());
            }
        }
        if e.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_'))
        {
            return true;
        }
        if NOW
            .iter()
            .any(|now| e.trim_start_matches('(').starts_with(now))
        {
            return true;
        }
        self.known_call(e, numbers, steps)
            || is_constant(e)
            || self.is_number_by_its_method(e)
            || numbers.iter().any(|name| name == e)
            || (self.language == Language::Python && self.known_name(e, steps))
    }

    /// `item for name in source`
    fn known_loop(&self, item: &str, rest: &str, numbers: &[String], steps: usize) -> bool {
        let Some((names, source)) = split_once(rest, " in ") else {
            return false;
        };
        let source = split_once(source, " if ").map_or(source, |(source, _)| source);
        let source = source.trim();
        let mut inside = numbers.to_vec();
        let mut names = names.split(',').map(|name| name.trim().to_string());
        if source.starts_with("range(") || self.known(source, numbers, steps - 1) {
            inside.extend(names);
        } else if source.starts_with("enumerate(") {
            inside.extend(names.next());
        }
        self.known(item, &inside, steps - 1)
    }

    fn known_call(&self, e: &str, numbers: &[String], steps: usize) -> bool {
        let known = |part: &str| self.known(part, numbers, steps - 1);
        // `", ".join(parts)`
        if let Some((mark, _)) = split_once(e, ".join(") {
            let open = mark.len() + ".join(".len() - 1;
            return extract_call_inner(e, open).is_some_and(|(inner, close)| {
                close + 1 == e.len() && known(mark) && known(&inner)
            });
        }
        let Some(open) = e.find('(') else {
            return false;
        };
        let Some((inner, close)) = extract_call_inner(e, open) else {
            return false;
        };
        if close + 1 != e.len() {
            return false;
        }
        let name = e[..open].trim();
        if HARMLESS_CALLS.contains(&name) {
            return true;
        }
        let args = split_top_level_args(&inner);
        if HANDING_ON.contains(&name) {
            return !args.is_empty() && args.iter().all(|arg| known(arg));
        }
        // `SORTS.get(sort, "id")`
        name.strip_suffix(".get").is_some_and(is_constant)
            && args.iter().skip(1).all(|default| known(default))
    }

    /// `params[:id].to_i`, `ids.size()`
    fn is_number_by_its_method(&self, e: &str) -> bool {
        let methods: &[&str] = match self.language {
            Language::Ruby => &[".to_i", ".to_f", ".size", ".length", ".count"],
            Language::Java => &[".size()", ".length()"],
            _ => return false,
        };
        let mut one_word = true;
        at_top_level(e, |_, c| {
            one_word = !c.is_whitespace();
            one_word
        });
        one_word && methods.iter().any(|method| e.ends_with(method))
    }

    /// Follows a Python name through its function. Every value it gets has to be known.
    fn known_name(&self, name: &str, steps: usize) -> bool {
        if name.is_empty() || !name.chars().all(is_name_part) {
            return false;
        }
        let function = Function::around(self.lines, self.line);
        if self.is_refused_unless_listed(name, &function, steps) {
            return true;
        }
        if has_word(&function.head, name) {
            return false;
        }
        let mut values = 0;
        for at in function.first..function.end {
            match binding(self.lines, at, name) {
                Binding::None => {}
                Binding::Unknown => return false,
                Binding::Value(value) => {
                    values += 1;
                    let there = Place { line: at, ..*self };
                    if !there.known(&value, &[], steps - 1) {
                        return false;
                    }
                }
            }
        }
        values > 0
    }

    /// `if sort not in SORTS:` with a `raise` or a `return` under it, above this line.
    fn is_refused_unless_listed(&self, name: &str, function: &Function, steps: usize) -> bool {
        let question = format!("if {name} not in ");
        let here = indent(&self.lines[self.line]);
        let guard = (function.first..self.line).rev().find(|&at| {
            indent(&self.lines[at]) <= here && self.lines[at].trim().starts_with(&question)
        });
        let Some(guard) = guard else {
            return false;
        };
        let line = self.lines[guard].trim();
        let Some((list, then)) = split_once(&line[question.len()..], ":") else {
            return false;
        };
        let below = self.lines[guard + 1..]
            .iter()
            .map(|line| line.trim())
            .find(|line| !line.is_empty())
            .unwrap_or_default();
        let then = if then.trim().is_empty() {
            below
        } else {
            then.trim()
        };
        let leaves = ["raise", "return", "abort(", "continue"]
            .iter()
            .any(|word| then.starts_with(word));
        let unchanged =
            (guard + 1..self.line).all(|at| matches!(binding(self.lines, at, name), Binding::None));
        let there = Place {
            line: guard,
            ..*self
        };
        let list = list.trim().trim_end_matches(".keys()");
        leaves && unchanged && there.known(list, &[], steps - 1)
    }
}

/// The inside of `[a, b]` or `{a, b}`.
fn in_list(e: &str) -> Option<&str> {
    let mut outside = false;
    at_top_level(e, |_, _| {
        outside = true;
        false
    });
    if outside || super::split_top_level_plus(e).len() > 1 {
        return None;
    }
    let inner = e
        .strip_prefix('[')
        .and_then(|e| e.strip_suffix(']'))
        .or_else(|| e.strip_prefix('{').and_then(|e| e.strip_suffix('}')))?;
    // `[a][b]` is no list
    let mut depth = 0;
    let closes = inner.chars().any(|c| {
        depth += i32::from(matches!(c, '[' | '{')) - i32::from(matches!(c, ']' | '}'));
        depth < 0
    });
    (!closes).then_some(inner)
}

/// Cuts at the first `sign` outside quotes and brackets.
fn split_once<'e>(e: &'e str, sign: &str) -> Option<(&'e str, &'e str)> {
    let mut at = None;
    at_top_level(e, |idx, _| {
        if e[idx..].starts_with(sign) {
            at = Some(idx);
        }
        at.is_none()
    });
    at.map(|at| (&e[..at], &e[at + sign.len()..]))
}

/// `TABLE`, `models.TABLE`, `Status.OPEN.value` and `SORTS[sort]`. The parts of a request that
/// have such a name (`request.GET`) are no constant.
fn is_constant(e: &str) -> bool {
    let mut path = String::new();
    at_top_level(e, |_, c| {
        path.push(c);
        true
    });
    // what is in brackets has to come last
    if !e.starts_with(path.as_str()) || (e.len() > path.len() && !e[path.len()..].starts_with('['))
    {
        return false;
    }
    let path = path.trim_end_matches(".value");
    let (owner, last) = path.rsplit_once('.').unwrap_or(("", path));
    let of_a_request = owner.to_ascii_lowercase().contains("req")
        || ["GET", "POST", "COOKIES", "META", "FILES"].contains(&last);
    last.len() > 1
        && last.starts_with(|c: char| c.is_ascii_uppercase())
        && last
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && path.chars().all(|c| is_name_part(c) || c == '.')
        && !of_a_request
}

fn is_name_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !is_name_part(c)).any(|w| w == word)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A Python function: its first line up to the colon, and the lines of its body.
struct Function {
    head: String,
    first: usize,
    end: usize,
}

impl Function {
    /// The function around a line, or the whole file when the line stands in none.
    fn around(lines: &[String], line: usize) -> Self {
        let mut least = indent(&lines[line]);
        // the last line of a head over several lines: `) -> None:`
        let mut closes_head = false;
        for at in (0..line).rev() {
            let text = lines[at].trim();
            if text.is_empty() {
                continue;
            }
            let here = indent(&lines[at]);
            let is_def = text.starts_with("def ") || text.starts_with("async def ");
            if is_def && (here < least || (closes_head && here == least)) {
                return Self::from_head(lines, at);
            }
            if here < least {
                least = here;
                closes_head = text.starts_with(')');
            }
        }
        Self {
            head: String::new(),
            first: 0,
            end: lines.len(),
        }
    }

    fn from_head(lines: &[String], def: usize) -> Self {
        let mut head = String::new();
        let mut first = def;
        while first < lines.len() {
            let line = lines[first].trim_end();
            head.push_str(line);
            head.push('\n');
            first += 1;
            if line.ends_with(':') {
                break;
            }
        }
        let end = (first..lines.len())
            .find(|&at| !lines[at].trim().is_empty() && indent(&lines[at]) <= indent(&lines[def]))
            .unwrap_or(lines.len());
        Self { head, first, end }
    }
}

/// What a line does to a name.
enum Binding {
    None,
    /// It gives the name this value, or adds it.
    Value(String),
    /// It gives the name a value that is not followed.
    Unknown,
}

fn binding(lines: &[String], at: usize, name: &str) -> Binding {
    let line = lines[at].trim();
    if !has_word(line, name) {
        return Binding::None;
    }
    let words: Vec<&str> = line
        .split(|c: char| !is_name_part(c))
        .filter(|w| !w.is_empty())
        .collect();
    let bound_in_passing = words
        .windows(2)
        .any(|pair| pair[1] == name && matches!(pair[0], "as" | "global" | "nonlocal"))
        || words.iter().position(|w| *w == "for").is_some_and(|start| {
            words[start..]
                .iter()
                .take_while(|w| **w != "in")
                .any(|w| *w == name)
        })
        || line.contains(&format!("{name} :="))
        || line.contains(&format!("{name}:="));
    if bound_in_passing {
        return Binding::Unknown;
    }
    if let Some(rest) = line.strip_prefix(name) {
        for method in [".append(", ".extend("] {
            if rest.starts_with(method) {
                let whole = statement(lines, at);
                let open = name.len() + method.len() - 1;
                return extract_call_inner(&whole, open)
                    .map_or(Binding::Unknown, |(inner, _)| Binding::Value(inner));
            }
        }
        if rest.starts_with(".insert(") {
            return Binding::Unknown;
        }
        if !rest.starts_with(is_name_part) && !rest.starts_with('.') {
            if let Some((before, value)) = assignment(rest) {
                // `name=value,` is an argument of a call that began above
                if before.is_empty() && is_open_argument(value) {
                    return Binding::None;
                }
                if before.is_empty() || before == "+" || before.starts_with(':') {
                    let whole = statement(lines, at);
                    let value = assignment(&whole[name.len()..]).map(|(_, value)| value.trim());
                    return value.map_or(Binding::Unknown, |v| Binding::Value(v.to_string()));
                }
                return Binding::Unknown;
            }
        }
        return Binding::None;
    }
    // `a, name = ..` and `a = name = ..`
    let mut left = "";
    let mut rest = line;
    while let Some((before, after)) = assignment(rest) {
        left = &line[..line.len() - after.len()];
        if has_word(before, name) {
            return Binding::Unknown;
        }
        rest = after;
    }
    if has_word(left, name) {
        return Binding::Unknown;
    }
    Binding::None
}

/// The two sides of the first `=` that sets a value.
fn assignment(line: &str) -> Option<(&str, &str)> {
    let mut at = None;
    let mut before = ' ';
    at_top_level(line, |idx, c| {
        let compares =
            line[idx + c.len_utf8()..].starts_with('=') || matches!(before, '=' | '!' | '<' | '>');
        if c == '=' && !compares {
            at = Some(idx);
        }
        before = c;
        at.is_none()
    });
    at.map(|at| (line[..at].trim(), &line[at + 1..]))
}

fn is_open_argument(value: &str) -> bool {
    let count = |c: char| value.matches(c).count();
    !value.starts_with(' ') && (value.ends_with(',') || count(')') > count('('))
}

/// A line with the lines below it that belong to its brackets.
fn statement(lines: &[String], at: usize) -> String {
    const MOST_LINES: usize = 40;
    let mut whole = String::new();
    for line in lines.iter().skip(at).take(MOST_LINES) {
        whole.push_str(line.trim());
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for c in whole.chars() {
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if matches!(c, '"' | '\'') => quote = Some(c),
                None => {
                    depth += i32::from(matches!(c, '(' | '[' | '{'))
                        - i32::from(matches!(c, ')' | ']' | '}'));
                }
            }
        }
        if depth <= 0 {
            break;
        }
        whole.push(' ');
    }
    whole
}
