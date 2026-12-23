//! What sets a name in a file, read line by line.

use super::text::split_top_level;

/// What gives a name its value where a line sees it.
pub(super) enum Binding {
    /// The nearest line above that sets it, with what it is set to.
    Set(usize, String),
    /// The head of a function or a loop around the line that takes it.
    Taken(usize),
    NotFound,
}

pub(super) fn binding_above(code: &[String], idx: usize, name: &str) -> Binding {
    if takes(&code[idx], name) {
        return Binding::Taken(idx);
    }
    let mut indent = indent_of(&code[idx]);
    for at in (0..idx).rev() {
        let line = &code[at];
        if line.trim().is_empty() {
            continue;
        }
        let own = indent_of(line);
        if own <= indent {
            if let Some(bound) = bound_value(line, name) {
                return Binding::Set(at, set_to(code, at, &bound));
            }
            if own < indent && (takes(line, name) || has_word(&head(code, at).1, name)) {
                return Binding::Taken(at);
            }
            indent = own;
        }
    }
    Binding::NotFound
}

/// The list that a loop in `line` runs over with `name`.
pub(super) fn list_of_loop(line: &str, name: &str) -> Option<String> {
    let rest = line
        .trim_start()
        .strip_prefix("for ")?
        .trim_start_matches('(');
    let rest = rest.strip_prefix("const ").unwrap_or(rest);
    let rest = rest.strip_prefix(name)?;
    let list = rest
        .strip_prefix(" of ")
        .or_else(|| rest.strip_prefix(" in "))?;
    let part = split_top_level(list, ':').swap_remove(0);
    Some(until_closed(&part).trim().to_string())
}

/// The names a language gives to blocks that look like the head of a method.
const BLOCKS: &[&str] = &[
    "if",
    "for",
    "while",
    "switch",
    "catch",
    "with",
    "function",
    "constructor",
];

/// Whether `name` is a plain parameter of the named function whose head ends in line `at`, and
/// then whether the file says anything about what goes into it: a call, a mention, a decorator, a
/// method that is handed to other code or a file of functions that the browser calls. `None` for
/// a callback and for a part of a parameter.
pub(super) fn is_plain_parameter(code: &[String], at: usize, name: &str) -> Option<bool> {
    let (first, head) = head(code, at);
    let open = head.find('(')?;
    let function = named_function(&head[..open])?;
    let close = open + super::text::closing_bracket(&head[open..])?;
    let is_plain = |parameter: &String| {
        let own = parameter.split([':', '=', '?']).next().unwrap_or_default();
        // `q = location.search`: the file shows where it may come from.
        let default = parameter
            .replace("=>", "")
            .split_once('=')
            .map(|(_, value)| value.trim().to_string());
        own.trim() == name
            && default.is_none_or(|d| super::text::is_literal(&d) || d == "None" || d == "null")
    };
    if !split_top_level(&head[open + 1..close], ',')
        .iter()
        .any(is_plain)
    {
        return None;
    }
    let is_an_export = |line: &str| {
        !line.contains('(')
            && ["export {", "export default ", "module.exports"]
                .iter()
                .any(|word| line.trim_start().starts_with(word))
    };
    let mentions = code
        .iter()
        .filter(|line| !is_an_export(line))
        .map(|line| words(line).filter(|word| *word == function).count());
    // A decorator may end in a bracket on a line of its own.
    let above = code[..first].iter().rev().find(|l| !l.trim().is_empty());
    let is_decorated = above.is_some_and(|line| line.trim().starts_with(['@', ')']));
    // A method of an object or of a class with a parent may be called by what it is handed to.
    let around = code[..first]
        .iter()
        .rev()
        .find(|l| !l.trim().is_empty() && indent_of(l) < indent_of(&code[first]));
    let is_handed_over = around.is_some_and(|line| {
        let is_class = words(line).any(|w| w == "class");
        !is_class || line.contains(" extends ") || line.contains('(')
    });
    Some(
        is_handed_over
            || mentions.sum::<usize>() > 1
            || is_decorated
            || code.iter().any(|line| line.contains("use server")),
    )
}

/// The name in `export async function name`, `def name`, `const name = async` or `async name`.
fn named_function(before: &str) -> Option<&str> {
    let mut words = before.split_whitespace().filter(|word| {
        ![
            "export",
            "default",
            "async",
            "public",
            "private",
            "static",
            "protected",
        ]
        .contains(word)
    });
    let first = words.next()?;
    let name = match first {
        "function" | "def" => words.next()?,
        "const" => words.next().filter(|_| words.next() == Some("="))?,
        _ => first,
    };
    (words.next().is_none() && name.chars().all(is_name) && !BLOCKS.contains(&name)).then_some(name)
}

/// Line `at`, with the lines above it when it ends a list of parameters on lines of their own, and
/// the first of these lines.
fn head(code: &[String], at: usize) -> (usize, String) {
    let line = &code[at];
    let closes_more = line.matches(')').count() > line.matches('(').count();
    if !line.trim_start().starts_with([')', '}']) || !closes_more {
        return (at, line.clone());
    }
    let is_above = |l: &String| !l.trim().is_empty() && indent_of(l) <= indent_of(line);
    let first = code[..at].iter().rposition(is_above).unwrap_or(at);
    (first, code[first..=at].join(" "))
}

/// Whether `line` sets `name` to a part of its value (`const { name } = x`, `name, other = x`).
pub(super) fn takes_apart(line: &str, name: &str) -> bool {
    let left = line.split('=').next().unwrap_or_default();
    left.contains(['{', '[', ',']) && has_word(left, name)
}

/// Whether what line `at` sets `name` to is what line `idx` sees: a constant of a block that is
/// still open there.
pub(super) fn is_constant_at(code: &[String], at: usize, idx: usize, name: &str) -> bool {
    declares_a_constant(&code[at])
        && stand_in_one_block(code, at, idx)
        && !code[at + 1..idx]
            .iter()
            .any(|line| stands_alone(line, name))
}

/// The one line that sets `name`, with what it is set to. `None` when another line of the file
/// sets it too, or may do so.
pub(super) fn only_binding(code: &[String], name: &str) -> Option<(usize, String)> {
    let mut bindings = all_bindings(code, name);
    let binding = bindings.pop().filter(|_| bindings.is_empty())?;
    let line = &code[binding.0];
    ((declares_a_constant(line) || line.trim_start().starts_with(name))
        && !code.iter().any(|line| may_set(line, name)))
    .then_some(binding)
}

fn declares_a_constant(line: &str) -> bool {
    let line = line.trim_start();
    let line = line.strip_prefix("export ").unwrap_or(line);
    line.starts_with("const ")
}

/// Whether `line` may be part of a longer list of names that are set.
fn stands_alone(line: &str, name: &str) -> bool {
    let line = line.trim().trim_end_matches(',');
    line == name || line.ends_with(&format!(": {name}"))
}

/// Whether `line` may set `name` in a way that `bound_value` does not read.
pub(super) fn may_set(line: &str, name: &str) -> bool {
    runs_over(line, name)
        || stands_alone(line, name)
        || [" as ", "global ", "nonlocal "]
            .iter()
            .any(|word| line.contains(&format!("{word}{name}")))
        || line.contains(&format!("{name} :="))
}

/// Whether a loop in `line` gives `name` one value after the other.
fn runs_over(line: &str, name: &str) -> bool {
    line.match_indices("for ").any(|(at, _)| {
        let rest = &line[at..];
        let end = rest.find(" of ").or_else(|| rest.find(" in "));
        end.is_some_and(|end| has_word(&rest[..end], name))
    })
}

/// Whether no line between `at` and `idx` leaves the block that line `at` stands in.
pub(super) fn stand_in_one_block(code: &[String], at: usize, idx: usize) -> bool {
    let own = indent_of(&code[at]);
    let mut depth = 0i32;
    code[at..=idx].iter().all(|line| {
        let stays = super::text::code_chars(line).into_iter().all(|(_, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            depth >= 0
        });
        stays && (line.trim().is_empty() || indent_of(line) >= own)
    })
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c| !is_name(c))
}

/// `text` up to the bracket that closes something opened before it.
fn until_closed(text: &str) -> &str {
    let mut depth = 0i32;
    for (at, c) in super::text::code_chars(text) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return &text[..at],
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    text
}

/// Whether `line` is the head of a function or a loop that gives `name` a value of its own.
fn takes(line: &str, name: &str) -> bool {
    let text = line.trim_start().trim_start_matches(['}', ' ']);
    let is_branch = [
        "if ", "if(", "elif ", "else ", "for ", "while ", "while(", "switch",
    ]
    .iter()
    .any(|word| text.starts_with(word));
    let arrow = line
        .match_indices("=>")
        .any(|(at, _)| has_word(parameters_before(&line[..at]), name));
    let is_head = line.contains("function")
        || text.starts_with("def ")
        || text.starts_with("async def ")
        || line.trim_end().ends_with('{') && line.contains('(');
    arrow
        || runs_over(line, name)
        || (is_head && !is_branch && !line.contains("=>") && has_word(line, name))
}

/// What stands between the brackets, or the one name, right before an arrow.
fn parameters_before(text: &str) -> &str {
    let text = text.trim_end();
    if !text.ends_with(')') {
        let start = text.rfind(|c: char| !is_name(c)).map_or(0, |at| at + 1);
        return text.get(start..).unwrap_or_default();
    }
    let mut depth = 0i32;
    for (at, c) in text.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return &text[at..];
                }
            }
            _ => {}
        }
    }
    text
}

pub(super) fn all_bindings(code: &[String], name: &str) -> Vec<(usize, String)> {
    (0..code.len())
        .filter_map(|at| {
            let bound = bound_value(&code[at], name)?;
            Some((at, set_to(code, at, &bound)))
        })
        .collect()
}

/// What line `at` sets a name to, given the rest of the line after `=`: with the lines that follow
/// while a bracket is open, they stand deeper, or they start with an operator.
fn set_to(code: &[String], at: usize, bound: &str) -> String {
    /// A longer value is data and no list of names.
    const LINES: usize = 60;
    let own = indent_of(&code[at]);
    let mut value = bound.to_string();
    let next = code.iter().skip(at + 1).take(LINES);
    for line in next.filter(|line| !line.trim().is_empty()) {
        let text = line.trim();
        let goes_on = value.is_empty()
            || super::text::leaves_a_bracket_open(&value)
            || (!code[at].trim_end().ends_with(';')
                && (indent_of(line) > own || text.starts_with(|c: char| "+?:.|&-*/%".contains(c))));
        if !goes_on {
            break;
        }
        value = format!("{value} {text}");
    }
    value.trim().trim_end_matches(';').to_string()
}

/// What `line` sets `name` to: `name = x`, `const { name } = x`, `const [name] = x`, `name += x`.
/// Of several declarations on a line (`let a = 1, b = x`) only the one of `name` is read.
pub(super) fn bound_value(line: &str, name: &str) -> Option<String> {
    let text = line.trim_start();
    if let Some(rest) = ["const ", "let ", "var "]
        .iter()
        .find_map(|kw| text.strip_prefix(kw))
    {
        let parts = split_top_level(rest, ',');
        let own = parts.iter().find_map(|part| bound_in(part, name));
        if own.is_some() && parts.len() > 1 {
            return own;
        }
    }
    bound_in(line, name)
}

fn bound_in(line: &str, name: &str) -> Option<String> {
    let mut from = 0;
    let at = loop {
        let at = from + line[from..].find('=')?;
        let next = line[at + 1..].chars().next();
        let previous = line[..at].chars().next_back();
        let is_plain =
            !matches!(next, Some('=' | '>')) && !matches!(previous, Some('=' | '!' | '<' | '>'));
        if is_plain {
            break at;
        }
        from = at + 1;
        if matches!(next, Some('=')) {
            from += 1;
        }
    };
    let left = line[..at]
        .trim()
        .trim_end_matches(['+', '-', '|', '&', '?']);
    if left.contains('(') && !left.contains(['{', '[']) || !has_word(left, name) {
        return None;
    }
    // `obj.name = x` sets a property, and `name: Type = x` the name.
    if left.contains(&format!(".{name}")) {
        return None;
    }
    Some(line[at + 1..].trim().trim_end_matches(';').to_string())
}

pub(super) fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

pub(super) fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

pub(super) fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(is_name)
            && !text[at + word.len()..].chars().next().is_some_and(is_name)
    })
}
