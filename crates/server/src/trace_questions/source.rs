//! One file as the checks of an answer read it: without comments, without the texts in it, with its
//! brackets, statements and functions. It is no parser. It knows the languages with brackets, and
//! Python and Ruby by how far a line is indented. Where it errs, a quote isn't found or a check
//! doesn't count, and the question stays open.

use std::ops::Range;

/// A pair of brackets, by the bytes of its two signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub open: usize,
    pub close: usize,
    /// `{` around statements, not around the keys of an object.
    pub is_block: bool,
}

/// A function, by the bytes from its parameters to the end of its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: Option<String>,
    pub params: Vec<String>,
    /// Its parameters, with the brackets around them.
    pub head: Range<usize>,
    pub range: Range<usize>,
    /// Handed to a call as it is written: `rows.map((row) => ...)` has `rows.map`.
    pub handed_to: Option<String>,
}

pub struct Source {
    pub path: String,
    /// The text without comments. Every byte stands where it stood.
    pub code: String,
    /// The same, also without what stands in quotes.
    pub bare: String,
    pub pairs: Vec<Pair>,
    pub functions: Vec<Function>,
    /// What a text puts together at run time stands in `bare` too: `a/${path}`.
    pub is_script: bool,
    /// Blocks go by how far a line is indented.
    pub by_indent: bool,
    starts: Vec<usize>,
}

fn ends_with(path: &str, ends: &[&str]) -> bool {
    let path = path.to_ascii_lowercase();
    ends.iter().any(|end| path.ends_with(end))
}

const SCRIPTS: &[&str] = &[
    ".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs", ".mts", ".cts", ".vue", ".svelte", ".astro",
];

fn by_indent(path: &str) -> bool {
    ends_with(path, &[".py", ".rb"])
}

/// What a sign opens at one place of a text.
enum Opens {
    Comment(usize),
    Text(usize),
    Nothing,
}

struct Lexer<'t> {
    text: &'t str,
    hash: bool,
    dashes: bool,
    slashes: bool,
    is_python: bool,
    is_rust: bool,
}

impl<'t> Lexer<'t> {
    fn of(path: &str, text: &'t str) -> Self {
        let sql = ends_with(path, &[".sql"]);
        let hash = [
            ".py", ".rb", ".php", ".sh", ".yml", ".yaml", ".toml", ".ex", ".exs",
        ];
        Self {
            text,
            hash: ends_with(path, &hash),
            dashes: sql || ends_with(path, &[".lua"]),
            slashes: !sql && !by_indent(path),
            is_python: ends_with(path, &[".py"]),
            is_rust: ends_with(path, &[".rs"]),
        }
    }

    /// The end of what opens at `at`. `before` is the last sign of code before it.
    fn opens(&self, at: usize, before: Option<char>) -> Opens {
        let rest = &self.text[at..];
        let line = rest.find('\n').unwrap_or(rest.len());
        let to = |end: &str, from: usize| {
            let found = rest.get(from..).and_then(|rest| rest.find(end));
            found.map_or(self.text.len(), |n| at + from + n + end.len())
        };
        if (self.slashes && rest.starts_with("//"))
            || (self.hash && rest.starts_with('#') && !rest.starts_with("#["))
            || (self.dashes && rest.starts_with("--"))
        {
            return Opens::Comment(at + line);
        }
        if rest.starts_with("/*") && !self.is_python {
            return Opens::Comment(to("*/", 2));
        }
        if rest.starts_with("<!--") {
            return Opens::Comment(to("-->", 4));
        }
        for quotes in ["\"\"\"", "'''"] {
            if self.is_python && rest.starts_with(quotes) {
                let end = to(quotes, 3);
                // A text that is a statement of its own is a comment to everybody who reads it.
                let own = self.text[..at].rsplit('\n').next().unwrap_or_default();
                let is_alone = own
                    .trim()
                    .chars()
                    .all(|c| matches!(c, 'r' | 'u' | 'R' | 'U'));
                return if is_alone {
                    Opens::Comment(end)
                } else {
                    Opens::Text(end)
                };
            }
        }
        let Some(sign) = rest.chars().next() else {
            return Opens::Nothing;
        };
        match sign {
            '"' | '\'' => {
                let end = closing(rest, sign, line);
                match end {
                    Some(end) if !self.is_rust || sign == '"' || end <= 4 => Opens::Text(at + end),
                    _ => Opens::Nothing,
                }
            }
            // A pattern between two strokes, and not a division.
            '/' if self.slashes && before.is_none_or(|c| "(,=:[!&|?{};>".contains(c)) => {
                closing(rest, '/', line).map_or(Opens::Nothing, |end| Opens::Text(at + end))
            }
            _ => Opens::Nothing,
        }
    }
}

/// The byte behind the sign that closes what `text` opens with, before `most`.
fn closing(text: &str, sign: char, most: usize) -> Option<usize> {
    let mut is_escaped = false;
    for (at, c) in text[..most].char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            c if c == sign => return Some(at + c.len_utf8()),
            _ => {}
        }
    }
    None
}

/// Put spaces for `range` and leave the line ends.
fn blank(out: &mut [u8], range: Range<usize>) {
    for byte in &mut out[range] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

/// The text without comments, and the same without what stands in quotes.
fn stripped(path: &str, text: &str) -> (String, String) {
    let lexer = Lexer::of(path, text);
    let mut code = text.as_bytes().to_vec();
    let mut bare = code.clone();
    let mut before = None;
    // Inside a template: how many brackets are open in the code of its `${`.
    let mut templates: Vec<usize> = Vec::new();
    let mut in_template = false;
    let mut at = 0;
    while at < text.len() {
        let Some(sign) = text[at..].chars().next() else {
            break;
        };
        let next = at + sign.len_utf8();
        if in_template {
            if text[at..].starts_with("${") {
                templates.push(0);
                in_template = false;
                blank(&mut bare, at..at + 2);
                before = Some('(');
                at += 2;
                continue;
            }
            let end = if sign == '\\' {
                next + text[next..].chars().next().map_or(0, char::len_utf8)
            } else {
                next
            };
            in_template = sign != '`';
            blank(&mut bare, at..end);
            at = end;
            continue;
        }
        match lexer.opens(at, before) {
            Opens::Comment(end) => {
                blank(&mut code, at..end);
                blank(&mut bare, at..end);
                at = end;
                continue;
            }
            Opens::Text(end) => {
                blank(&mut bare, at + 1..end - 1);
                before = Some('"');
                at = end;
                continue;
            }
            Opens::Nothing => {}
        }
        match (sign, templates.last_mut()) {
            ('`', _) if lexer.slashes => {
                in_template = true;
                blank(&mut bare, at..next);
            }
            ('{', Some(open)) => *open += 1,
            ('}', Some(0)) => {
                templates.pop();
                in_template = true;
                blank(&mut bare, at..next);
            }
            ('}', Some(open)) => *open -= 1,
            _ => {}
        }
        if !sign.is_whitespace() {
            before = Some(sign);
        }
        at = next;
    }
    let text = |bytes| String::from_utf8(bytes).unwrap_or_default();
    (text(code), text(bare))
}

fn in_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// The name that ends `text`, with the names before its dots: `rows.map`.
fn last_chain(text: &str) -> &str {
    let text = text.trim_end();
    let from = text
        .char_indices()
        .rev()
        .find(|(_, c)| !in_name(*c) && !matches!(c, '.' | '?'));
    &text[from.map_or(0, |(at, c)| at + c.len_utf8())..]
}

fn last_name(text: &str) -> &str {
    let chain = last_chain(text);
    chain.rsplit(['.', '?']).next().unwrap_or(chain)
}

fn pairs_of(bare: &str) -> Vec<Pair> {
    let mut open: Vec<(usize, char, bool)> = Vec::new();
    let mut pairs = Vec::new();
    for (at, sign) in bare.char_indices() {
        match sign {
            '(' | '[' => open.push((at, sign, false)),
            '{' => {
                let before = bare[..at].trim_end();
                let is_object = before.ends_with(['(', ',', ':', '=', '[', '?', '|', '&'])
                    || matches!(
                        last_name(before),
                        "return" | "const" | "let" | "var" | "import" | "export"
                    );
                open.push((at, sign, !is_object));
            }
            ')' | ']' | '}' => {
                let wanted = match sign {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                // A bracket that closes nothing is passed over, one that nothing closes is dropped.
                let Some(found) = open.iter().rposition(|(_, sign, _)| *sign == wanted) else {
                    continue;
                };
                open.truncate(found + 1);
                if let Some((from, _, is_block)) = open.pop() {
                    pairs.push(Pair {
                        open: from,
                        close: at,
                        is_block,
                    });
                }
            }
            _ => {}
        }
    }
    pairs
}

/// Code with every run of spaces and line ends as one space, so that a quote may be laid out in
/// its own way.
pub fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The parts of a list between the commas that stand in no bracket.
pub fn parts(text: &str) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0i32, 0, Vec::new());
    for (at, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth <= 0 => {
                out.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c| !in_name(c))
        .filter(|w| w.starts_with(|c: char| !c.is_numeric()) && !w.is_empty())
}

/// The names of a list of parameters, also of those taken out of an object.
fn params_of(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for part in parts(text) {
        // Without the type and the value that stands for a missing one.
        let mut depth = 0i32;
        let end = part.char_indices().find(|(_, c)| {
            match c {
                '(' | '[' | '{' | '<' => depth += 1,
                ')' | ']' | '}' | '>' => depth -= 1,
                _ => {}
            }
            depth <= 0 && matches!(c, ':' | '=')
        });
        let own = &part[..end.map_or(part.len(), |(at, _)| at)];
        names.extend(words(own).map(str::to_string));
    }
    names
}

const NO_FUNCTION: &[&str] = &[
    "if",
    "for",
    "while",
    "switch",
    "catch",
    "with",
    "return",
    "match",
    "elseif",
    "foreach",
    "using",
    "lock",
    "synchronized",
    "await",
    "",
];

impl Source {
    pub fn of(path: &str, text: &str) -> Self {
        let (code, bare) = stripped(path, text);
        let pairs = pairs_of(&bare);
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let mut source = Self {
            path: path.to_string(),
            code,
            bare,
            pairs,
            functions: Vec::new(),
            is_script: ends_with(path, SCRIPTS),
            by_indent: by_indent(path),
            starts,
        };
        source.functions = if by_indent(path) {
            source.indented()
        } else {
            source.bracketed()
        };
        source
    }

    /// The 1-based line of the byte `at`.
    pub fn line(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at)
    }

    /// The bytes of a 1-based line, without its end.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let of = |n: usize| self.starts.get(n).copied();
        let start = of(line.saturating_sub(1)).unwrap_or(self.code.len());
        let end = of(line).map_or(self.code.len(), |next| next - 1);
        start..end.max(start)
    }

    /// Where a quote stands, laid out in any way: the hit nearest to `lines`, at most `near` lines
    /// beside them.
    pub fn find(&self, quote: &str, lines: Range<usize>, near: usize) -> Option<Range<usize>> {
        let from = self
            .line_range(lines.start.saturating_sub(near).max(1))
            .start;
        let to = self.line_range(lines.end + near).end;
        let mut squeezed = String::new();
        let mut at = Vec::new();
        for (n, c) in self.code.get(from..to)?.char_indices() {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == ' ' && squeezed.ends_with(' ') {
                continue;
            }
            squeezed.push(c);
            at.extend(std::iter::repeat_n(from + n, c.len_utf8()));
        }
        let hits = squeezed.match_indices(quote).map(|(hit, _)| {
            let last = at[hit + quote.len() - 1];
            let end = last + self.code[last..].chars().next().map_or(1, char::len_utf8);
            at[hit]..end
        });
        hits.min_by_key(|hit| {
            let (first, last) = (self.line(hit.start), self.line(hit.end));
            let is_inside = first <= lines.end && last >= lines.start;
            (!is_inside, first.abs_diff(lines.start))
        })
    }

    /// The end of the expression that starts at `from`: before the comma, the semicolon or the
    /// bracket that ends it, or at a line end behind which nothing goes on.
    pub fn end_of(&self, from: usize) -> usize {
        let mut depth = 0i32;
        let rest = &self.bare[from..];
        for (at, c) in rest.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth < 0 {
                        return from + at;
                    }
                }
                ',' | ';' if depth == 0 => return from + at,
                '\n' if depth == 0 => {
                    let before = rest[..at].trim_end();
                    let after = rest[at..].trim_start();
                    let goes_on = before.is_empty()
                        || before.ends_with([
                            '=', '+', '-', '*', '/', '&', '|', '?', ':', '.', '>', '\\',
                        ])
                        || matches!(last_name(before), "await" | "return" | "new")
                        || after.starts_with(['.', '?', ':', '+', '&', '|', '*'])
                        || after.starts_with("->");
                    if !goes_on {
                        return from + at;
                    }
                }
                _ => {}
            }
        }
        self.bare.len()
    }

    /// The whole statement around `at`: every bracket open there up to the block, and what a chain
    /// goes on with.
    pub fn statement(&self, at: usize) -> Range<usize> {
        let block = self.block(at).map_or(0, |pair| pair.open + 1);
        let around = self
            .pairs
            .iter()
            .filter(|p| p.open >= block && p.open <= at && at <= p.close);
        let outer = around.map(|p| p.open).min().unwrap_or(at);
        let mut start = self.line_range(self.line(outer)).start.max(block);
        // A chain or an argument may start lines before.
        while start > block && self.bare[start..].trim_start().starts_with(['.', '?']) {
            start = self.line_range(self.line(start) - 1).start.max(block);
        }
        let mut end = self.end_of(outer);
        while self.bare[end..].starts_with(',') {
            end = self.end_of(end + 1);
        }
        start..end.max(at)
    }

    /// `range` with the ends of every bracket that opens in it.
    pub fn whole(&self, range: &Range<usize>) -> Range<usize> {
        let open = self.pairs.iter().filter(|p| range.contains(&p.open));
        let end = open.map(|p| p.close + 1).max().unwrap_or(range.end);
        range.start..end.max(range.end)
    }

    /// What runs at a line: the statement that it ends, or stands in.
    pub fn used_at(&self, line: usize) -> Range<usize> {
        let line = self.line_range(line);
        let text = &self.bare[line.clone()];
        let first = line.start + (text.len() - text.trim_start().len());
        let last = line.start + text.trim_end().len();
        let whole = self.statement(last.saturating_sub(1).max(first));
        // A handler that starts in this line is more than the line.
        let is_open = whole.end > line.end && self.block(whole.end.max(1) - 1) != self.block(first);
        if is_open {
            first..last.max(first)
        } else {
            whole
        }
    }

    /// The innermost block around `at`.
    pub fn block(&self, at: usize) -> Option<Pair> {
        let around = self
            .pairs
            .iter()
            .filter(|p| p.is_block && p.open < at && at <= p.close);
        around.max_by_key(|p| p.open).copied()
    }

    /// The functions around `at`, the innermost first.
    pub fn around(&self, at: usize) -> Vec<&Function> {
        let mut found: Vec<_> = self
            .functions
            .iter()
            .filter(|f| f.range.contains(&at))
            .collect();
        found.sort_by_key(|f| f.range.end - f.range.start);
        found
    }

    /// How far the line of `at` is indented.
    pub fn indent(&self, at: usize) -> usize {
        let line = &self.bare[self.line_range(self.line(at))];
        line.len() - line.trim_start().len()
    }

    fn pair_closed_at(&self, close: usize) -> Option<&Pair> {
        self.pairs.iter().find(|p| p.close == close)
    }

    /// The name something is defined under when its definition starts at `at`, or the call it is
    /// handed to.
    fn named(&self, at: usize) -> (Option<String>, Option<String>) {
        let mut before = self.bare[..at].trim_end();
        loop {
            let word = last_name(before);
            if !matches!(word, "async" | "function" | "static") {
                break;
            }
            before = before[..before.len() - word.len()].trim_end();
        }
        let name = |text: &str| {
            let name = last_name(text);
            (!name.is_empty()).then(|| name.to_string())
        };
        if let Some(before) = before.strip_suffix('=') {
            // `const wipe: Handler = `
            let before = before.trim_end();
            let line = before.rsplit(['\n', ';']).next().unwrap_or(before);
            let own = line.split(':').next().unwrap_or(line);
            return (name(own), None);
        }
        if let Some(before) = before.strip_suffix(':') {
            return (name(before), None);
        }
        let around = self.pairs.iter().filter(|p| p.open < at && at < p.close);
        let call = around
            .max_by_key(|p| p.open)
            .filter(|p| self.bare[p.open..].starts_with('('));
        let callee = call.map(|p| last_chain(strip_types(&self.bare[..p.open])).to_string());
        (None, callee.filter(|callee| !callee.is_empty()))
    }

    fn bracketed(&self) -> Vec<Function> {
        let mut found = Vec::new();
        for (arrow, _) in self.bare.match_indices("=>") {
            let before = self.bare[..arrow].trim_end();
            let head = self.head_of(before);
            let (head, params) = match head {
                Some(pair) => (
                    pair.open..pair.close + 1,
                    params_of(&self.bare[pair.open + 1..pair.close]),
                ),
                None => {
                    let name = last_name(before);
                    let own = before.len() - name.len()..before.len();
                    (own, vec![name.to_string()])
                }
            };
            let from = head.start;
            let body = arrow + 2 + leading_space(&self.bare[arrow + 2..]);
            let (name, handed_to) = self.named(from);
            found.push(Function {
                name,
                params,
                head,
                range: from..self.end_of(body),
                handed_to,
            });
        }
        for block in self.pairs.iter().filter(|p| p.is_block) {
            let before = self.bare[..block.open].trim_end();
            let Some(head) = self.head_of(before) else {
                continue;
            };
            let own = strip_types(&self.bare[..head.open]).trim_end();
            let mut name = last_name(own);
            if NO_FUNCTION.contains(&name) {
                continue;
            }
            let mut found_as = (Some(name.to_string()), None);
            if name == "function" || name == "func" || name == "fn" {
                name = "";
                found_as = self.named(own.len());
            }
            let _ = name;
            found.push(Function {
                name: found_as.0,
                params: params_of(&self.bare[head.open + 1..head.close]),
                head: head.open..head.close + 1,
                range: head.open..block.close + 1,
                handed_to: found_as.1,
            });
        }
        found
    }

    /// The parameters that `before` ends with, a type of what is given back behind them.
    fn head_of(&self, before: &str) -> Option<Pair> {
        if before.ends_with(')') {
            return self.pair_closed_at(before.len() - 1).copied();
        }
        let close = before.rfind(')')?;
        let between = before[close + 1..].trim_start();
        let is_type = between.starts_with([':', '-'])
            || between.starts_with("throws")
            || between.starts_with("async");
        let is_short = between.len() < 200 && !between.contains([';', '=', '\n']);
        // `Promise<() => void>` has brackets of its own.
        let pair = self.pair_closed_at(close).copied()?;
        (is_type && is_short).then_some(pair)
    }

    fn indented(&self) -> Vec<Function> {
        let mut found = Vec::new();
        let lines = self.starts.len();
        for line in 1..=lines {
            let range = self.line_range(line);
            let text = &self.bare[range.clone()];
            let own = text.trim_start().trim_start_matches("async ").trim_start();
            let Some(head) = own.strip_prefix("def ") else {
                continue;
            };
            let name: String = head
                .trim_start_matches("self.")
                .chars()
                .take_while(|c| in_name(*c))
                .collect();
            let open = range.start + text.find('(').unwrap_or(text.len());
            let pair = self.pairs.iter().find(|p| p.open == open);
            let params = pair.map_or_else(Vec::new, |p| params_of(&self.bare[p.open + 1..p.close]));
            let indent = text.len() - text.trim_start().len();
            let from = pair.map_or(range.end, |p| p.close);
            let mut end = self.line_range(self.line(from)).end;
            for next in self.line(from) + 1..=lines {
                let range = self.line_range(next);
                let text = &self.bare[range.clone()];
                if text.trim().is_empty() {
                    continue;
                }
                if text.len() - text.trim_start().len() <= indent {
                    break;
                }
                end = range.end;
            }
            found.push(Function {
                name: Some(name),
                params,
                head: pair.map_or(range.clone(), |p| p.open..p.close + 1),
                range: range.start..end,
                handed_to: None,
            });
        }
        found
    }
}

fn leading_space(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

/// `map<Row>` without the types: the call is `map`.
pub(super) fn strip_types(text: &str) -> &str {
    let text = text.trim_end();
    if !text.ends_with('>') || text.ends_with("=>") {
        return text;
    }
    let mut depth = 0i32;
    for (at, c) in text.char_indices().rev() {
        match c {
            '>' => depth += 1,
            '<' => {
                depth -= 1;
                if depth == 0 {
                    return &text[..at];
                }
            }
            '\n' | ';' => break,
            _ => {}
        }
    }
    text
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
