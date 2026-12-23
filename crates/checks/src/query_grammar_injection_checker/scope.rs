//! What sets a name in a file, read line by line.

use super::text::split_top_level;

/// Why no binding above a line sets a name.
pub(super) enum NoBinding {
    /// A function or a loop around the line gives the name its value, here with the line and the
    /// list it runs over, where there is one (`ids.map((id) => ...)`, `for (const id of ids)`).
    Taken(Option<(usize, String)>),
    NotFound,
}

/// The nearest line above that sets `name` where line `idx` can see it, with what it is set to.
pub(super) fn binding_above(
    code: &[String],
    idx: usize,
    name: &str,
) -> Result<(usize, String), NoBinding> {
    let taken = |at: usize| NoBinding::Taken(list_of(&code[at], name).map(|list| (at, list)));
    if takes(&code[idx], name) {
        return Err(taken(idx));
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
                return Ok((at, set_to(code, at, &bound)));
            }
            if own < indent && takes(line, name) {
                return Err(taken(at));
            }
            if own < indent && takes_over_lines(code, at, name) {
                return Err(NoBinding::Taken(None));
            }
            indent = own;
        }
    }
    Err(NoBinding::NotFound)
}

/// The list that gives `name` its values one by one in `line`.
fn list_of(line: &str, name: &str) -> Option<String> {
    for word in [" of ", " in "] {
        for (at, _) in line.match_indices(word) {
            let is_loop = line[..at].contains("for") && line[..at].ends_with(name);
            if is_loop {
                let rest = &line[at + word.len()..];
                let part = |c: char| split_top_level(rest, c).swap_remove(0);
                let end = part(':').len().min(until_closed(rest).len());
                return Some(rest[..end].trim().to_string());
            }
        }
    }
    line.match_indices("=>").find_map(|(at, _)| {
        let head = &line[..at];
        let parameters = parameters_before(head);
        if !has_word(parameters, name) {
            return None;
        }
        let call = head.trim_end().strip_suffix(parameters)?.trim_end();
        let call = call
            .trim_end_matches("async")
            .trim_end()
            .strip_suffix('(')?;
        let (list, _) = call.rsplit_once('.')?;
        let list = list.rsplit(" = ").next().unwrap_or(list).trim_start();
        let list = list.strip_prefix("return ").unwrap_or(list);
        Some(list.strip_prefix("await ").unwrap_or(list).to_string())
    })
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
    let is_branch = ["if ", "if(", "elif ", "else ", "while ", "while(", "switch"]
        .iter()
        .any(|word| text.starts_with(word));
    let arrow = line
        .match_indices("=>")
        .any(|(at, _)| has_word(parameters_before(&line[..at]), name));
    let is_head = line.contains("function")
        || text.starts_with("def ")
        || text.starts_with("async def ")
        || text.starts_with("for ")
        || line.trim_end().ends_with('{') && line.contains('(');
    let loops = line.contains(&format!(" for {name} in "));
    arrow || loops || (is_head && !is_branch && !line.contains("=>") && has_word(line, name))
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

/// Whether line `at` ends a list of parameters that stand on lines of their own, `name` among
/// them.
fn takes_over_lines(code: &[String], at: usize, name: &str) -> bool {
    let line = code[at].trim();
    if !line.starts_with(')') || !line.ends_with(['{', '>', ':']) {
        return false;
    }
    let own = indent_of(&code[at]);
    code[..at]
        .iter()
        .rev()
        .take_while(|l| l.trim().is_empty() || indent_of(l) > own)
        .any(|l| has_word(l, name))
}

/// The lines between `from` and `to` that set `name`, in a block or not.
pub(super) fn bindings_between(
    code: &[String],
    from: usize,
    to: usize,
    name: &str,
) -> Vec<(usize, String)> {
    all_bindings(code, name)
        .into_iter()
        .filter(|(at, _)| *at > from && *at < to)
        .collect()
}

pub(super) fn all_bindings(code: &[String], name: &str) -> Vec<(usize, String)> {
    (0..code.len())
        .filter_map(|at| {
            let bound = bound_value(&code[at], name)?;
            Some((at, set_to(code, at, &bound)))
        })
        .collect()
}

/// What line `at` sets a name to, given the rest of the line after `=`: the next line where the
/// value starts there, and what a form field gives where the name is a state value.
fn set_to(code: &[String], at: usize, bound: &str) -> String {
    let bound = if bound.is_empty() {
        code.get(at + 1)
            .map_or("", |next| next.trim().trim_end_matches(';'))
    } else {
        bound
    };
    state_input(code, &code[at], bound)
}

/// `[search, setSearch] = useState('')` holds what a form field gives to `setSearch`.
fn state_input(code: &[String], line: &str, bound: &str) -> String {
    if !bound.trim_start().starts_with("useState") {
        return bound.to_string();
    }
    let setter = line
        .split_once(',')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(setter, _)| setter.trim())
        .filter(|setter| !setter.is_empty());
    let takes_a_field = setter.is_some_and(|setter| {
        code.iter().any(|l| {
            l.contains(&format!("{setter}(")) && l.contains("arget.value")
                || l.contains(&format!("onChangeText={{{setter}}}"))
        })
    });
    if takes_a_field {
        "event.target.value".to_string()
    } else {
        String::new()
    }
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
