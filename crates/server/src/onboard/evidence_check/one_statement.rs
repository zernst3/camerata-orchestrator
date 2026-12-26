//! Whether the parts of a quote belong to one statement of the file.
//!
//! A quote with parts left out can put the head of one policy above the condition of the next, and
//! every word of it is in the file. So the lines that were left out are read too: a part counts
//! when it stands inside the statement the quote is in, or right beside it in the same block. This
//! goes by the shape of the lines, not by a parser, and what the shape does not settle is not one
//! statement.
//!
//! - A database statement goes on until its semicolon, or until a line that begins another one. A
//!   body in dollar quotes is part of it.
//! - Any other statement goes on over the lines that are indented further than its first line, and
//!   over a line at its own indentation that begins with a bracket or an operator, until the brace
//!   that closes it.
//! - An annotation such as `@Public()` belongs to the statement right below it.

/// What the quote says about a line of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// The line, or some of it, is quoted.
    Quoted,
    /// The quote leaves the line out.
    LeftOut,
    /// The first line of a part after lines that were left out. `whole_line` when the part starts
    /// where the line does, so the quote does not hide what the line begins with.
    PartStarts { whole_line: bool },
}

/// One line of the file that is not blank.
pub(super) struct Line<'t> {
    /// The words of the line with one space between them.
    pub(super) text: &'t str,
    pub(super) indent: usize,
    pub(super) role: Role,
}

/// Whether no part of a quote starts in another statement than the one before the gap. `lines` are
/// the lines from the first of the quote to the first of its last part.
///
/// The statement that counts is the innermost quoted one that holds the last line before the gap: of
/// a class and a method in it, the method. The gap may end inside it or at a line beside it, never
/// inside another one that the quote doesn't show.
pub(super) fn is_one_statement<'t>(lines: impl Iterator<Item = Line<'t>>) -> bool {
    let lines: Vec<Line<'t>> = lines
        .map(|line| Line {
            indent: depth(&line),
            ..line
        })
        .collect();
    // The quoted statements that are open, each inside the one before it.
    let mut open: Vec<Statement<'t>> = Vec::new();
    // The gap went past the end of the innermost one and is still in the block that holds it.
    let mut beside = false;
    let mut last_quoted = 0;
    let mut least_in_gap = usize::MAX;
    for (i, line) in lines.iter().enumerate() {
        let part_starts = matches!(line.role, Role::PartStarts { .. });
        if !part_starts && is_comment(line.text) {
            continue;
        }
        if line.role == Role::LeftOut {
            let Some(innermost) = open.last_mut() else {
                return false;
            };
            least_in_gap = least_in_gap.min(line.indent);
            if begins_sql_definition(line.text) {
                return false;
            }
            if !beside && innermost.goes_on(line) {
                continue;
            }
            beside = innermost.is_followed_by(line) || (beside && line.indent > innermost.indent);
            if !beside {
                return false;
            }
            continue;
        }
        if let Role::PartStarts { whole_line } = line.role {
            let Some(innermost) = open.last_mut() else {
                return false;
            };
            let is_inside = !beside && innermost.goes_on(line);
            // The quote hides how the line begins: it has to stand inside the last quoted line.
            let is_hidden =
                !whole_line && !innermost.is_sql && least_in_gap.min(line.indent) <= last_quoted;
            if is_hidden || !(is_inside || (whole_line && innermost.is_followed_by(line))) {
                return false;
            }
            if !is_inside {
                open.pop();
                open.push(Statement::begun_by(line));
            }
        } else {
            while open.last_mut().is_some_and(|s| !s.goes_on(line)) {
                open.pop();
            }
        }
        // A brace may stand on a line of its own, right under the head of what it opens.
        let next_is_deeper = lines[i + 1..]
            .iter()
            .find(|next| !is_comment(next.text))
            .is_some_and(|next| next.indent > line.indent || next.text == "{");
        let begins_another = open.last().is_none_or(|s| {
            begins_sql_definition(line.text) && line.text != s.first_line
                || !s.is_sql
                    && line.indent > s.indent
                    && (next_is_deeper || belongs_to_the_next(line.text))
        });
        if begins_another {
            open.push(Statement::begun_by(line));
        }
        beside = false;
        last_quoted = line.indent;
        least_in_gap = usize::MAX;
    }
    true
}

/// How deep a line stands. The dash of a list item may stand right under its key, so it counts as
/// half a step deeper than other lines at its indentation.
fn depth(line: &Line<'_>) -> usize {
    2 * line.indent + usize::from(line.text.starts_with("- "))
}

/// Whether the line is an annotation of the statement below it, such as `@Public()`.
fn belongs_to_the_next(text: &str) -> bool {
    text.starts_with('@')
        || text.starts_with("#[")
        || (text.starts_with('[') && text.ends_with(']'))
}

/// A statement whose lines are read one after another.
struct Statement<'t> {
    first_line: &'t str,
    indent: usize,
    is_sql: bool,
    /// Inside the dollar quotes of a database function.
    in_body: bool,
    /// The semicolon of a database statement, or the closing brace of any other, was read.
    ended: bool,
}

impl<'t> Statement<'t> {
    fn begun_by(line: &Line<'t>) -> Self {
        let mut statement = Self {
            first_line: line.text,
            indent: line.indent,
            is_sql: begins_sql(line.text),
            in_body: false,
            ended: false,
        };
        statement.read_end(line.text);
        statement
    }

    /// Whether `line`, the next one, is still part of the statement.
    fn goes_on(&mut self, line: &Line<'_>) -> bool {
        if self.is_sql {
            let another = line.indent < self.indent
                || (line.indent == self.indent && begins_sql_definition(line.text));
            if !self.in_body && (self.ended || another) {
                return false;
            }
            self.read_end(line.text);
            return true;
        }
        if self.ended || line.indent < self.indent {
            return false;
        }
        if line.indent > self.indent {
            return true;
        }
        self.ended = line.text.starts_with('}') && !line.text.ends_with(['{', '(', '[']);
        line.text == "{" || line.text.starts_with(GOES_ON_WITH)
    }

    /// Whether `line` may be the next statement of the same block. At the left edge there is no
    /// block, only the file. Two statements that begin alike are what a false quote is made of. An
    /// annotation says something about the statement right below it and about no later one.
    fn is_followed_by(&self, line: &Line<'_>) -> bool {
        !self.is_sql
            && self.indent > 1
            && !belongs_to_the_next(self.first_line)
            && line.indent == self.indent
            && first_words(self.first_line) != first_words(line.text)
    }

    /// Look for the semicolon that ends a database statement, outside its dollar quotes.
    fn read_end(&mut self, text: &str) {
        if !self.is_sql {
            return;
        }
        let mut rest = text;
        loop {
            let quote = dollar_quote(rest);
            let before = &rest[..quote.map_or(rest.len(), |(at, _)| at)];
            self.ended |= !self.in_body && before.contains(';');
            let Some((_, after)) = quote else {
                return;
            };
            self.in_body = !self.in_body;
            rest = &rest[after..];
        }
    }
}

/// How a line begins that goes on with the statement above it at the same indentation: the end of
/// a list of parameters, the end of a body, an operator. The brace of a body stands alone; with more
/// behind it, it is the next item of a list.
const GOES_ON_WITH: [char; 11] = [')', ']', '}', '>', ',', ':', '?', '=', '+', '&', '|'];

/// Whether the whole line is a comment. `#readAll()` is a private method and `*readAll()` a
/// generator, so a sign that has another use counts only when no word is joined to it.
fn is_comment(text: &str) -> bool {
    let stands_apart = |sign: char| {
        text.strip_prefix(sign)
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    };
    if text.starts_with("#[") {
        return false;
    }
    let closed = text.split_once("*/").map(|(_, after)| after.trim());
    match closed {
        Some(code) if !code.is_empty() => false,
        _ => {
            ["//", "--", "/*"].iter().any(|sign| text.starts_with(sign))
                || stands_apart('#')
                || stands_apart('*')
        }
    }
}

/// The first two words of `text` in lower case.
fn first_words(text: &str) -> (String, String) {
    let mut words = text.split(' ').map(str::to_lowercase);
    (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    )
}

/// Whether `text` begins a database statement that changes what is defined or who may use it. No
/// clause of another statement begins with these words.
fn begins_sql_definition(text: &str) -> bool {
    let (first, second) = first_words(text);
    let named = second.starts_with(|c: char| c.is_alphabetic() || c == '"');
    named
        && matches!(
            first.as_str(),
            "create" | "alter" | "drop" | "grant" | "revoke"
        )
}

/// Whether `text` begins a database statement.
fn begins_sql(text: &str) -> bool {
    let (first, second) = first_words(text);
    begins_sql_definition(text)
        || matches!(
            (first.as_str(), second.as_str()),
            ("insert", "into") | ("delete", "from") | ("comment", "on")
        )
        || (first == "do" && second.starts_with('$'))
        || (matches!(first.as_str(), "select" | "update")
            && second.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '"' | '*' | '_')))
}

/// Where the first dollar quote of `text`, such as `$$` or `$body$`, starts and ends.
fn dollar_quote(text: &str) -> Option<(usize, usize)> {
    text.match_indices('$').find_map(|(at, _)| {
        let tag = text[at + 1..].split('$').next()?;
        let after = at + 1 + tag.len() + 1;
        let is_tag = !tag.starts_with(|c: char| c.is_ascii_digit())
            && tag.chars().all(|c| c.is_alphanumeric() || c == '_');
        (is_tag && after <= text.len()).then_some((at, after))
    })
}
