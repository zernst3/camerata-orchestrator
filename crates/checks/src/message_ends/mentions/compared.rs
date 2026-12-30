//! A text of Python that is put together and only compared: `f"app.{name}" in KNOWN`. Nothing is
//! sent or received there under that name.

/// Whether the text around `start` is one, and nothing else is done with it.
pub(super) fn is_only_compared(text: &str, start: usize) -> bool {
    let Some(before) = text.get(..start) else {
        return false;
    };
    let Some(quote) = before.chars().next_back().filter(|c| "\"'".contains(*c)) else {
        return false;
    };
    let before = before[..before.len() - 1].trim_end_matches(['f', 'F', 'r', 'R']);
    let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
    let rest = &text[start..];
    let len = rest.find('\n').unwrap_or(rest.len());
    let Some(end) = rest[..len].find(quote) else {
        return false;
    };
    let after = &rest[end + 1..];
    if is_compared(line, after) {
        return true;
    }
    // `full = f"app.{name}"`
    let Some((name, "")) = line.split_once(" = ").map(|(a, b)| (a.trim(), b.trim())) else {
        return false;
    };
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let is_whole = after.split('\n').next().is_none_or(|a| a.trim().is_empty());
    let indent = line.len() - line.trim_start().len();
    if !is_whole || indent == 0 || name.is_empty() || !name.chars().all(is_name) {
        return false;
    }
    let function = &after[..end_of_function(after, indent)];
    let mut uses = function.match_indices(name).filter(|(at, _)| {
        let is_in = |c: Option<char>| c.is_some_and(is_name);
        !is_in(function[..*at].chars().next_back())
            && !is_in(function[at + name.len()..].chars().next())
    });
    let is_quiet = |(at, _): (usize, &str)| {
        let before = &function[..at];
        let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
        is_compared(line, &function[at + name.len()..])
    };
    uses.next().is_some_and(is_quiet) && uses.all(is_quiet)
}

fn is_compared(before: &str, after: &str) -> bool {
    let after = after.trim_start_matches([' ', '\t']);
    let signs = ["==", "!=", "in ", "not in ", ".startswith(", ".endswith("];
    let before = before.trim_end();
    signs.iter().any(|sign| after.starts_with(sign))
        || before.ends_with("==")
        || before.ends_with("!=")
}

/// Where the function ends that a line with this `indent` stands in.
fn end_of_function(text: &str, indent: usize) -> usize {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let own = line.trim_start();
        let starts = ["def ", "async def ", "class ", "@"];
        let is_other = starts.iter().any(|start| own.starts_with(start));
        let depth = line.len() - own.len();
        if !own.is_empty() && (depth == 0 || (is_other && depth < indent)) {
            return at;
        }
        at += line.len();
    }
    text.len()
}
