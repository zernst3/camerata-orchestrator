//! Where a file is certainly code, so that a bare word there is a variable.
//!
//! In YAML, a shell script, a comment or a text of several lines a bare word is the value itself.
//! So a place counts as code only when this module has read the file up to there: the comments and
//! texts of the few languages in [`Language::of`]. Any other file, and any file that reads
//! strangely (a text that is not closed, brackets that don't pair), has no certain place at all.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// JavaScript and TypeScript; `true` when markup (JSX) may stand in it.
    Script(bool),
    Python,
    Go,
}

/// The certain places of one file, read when the first one is asked about.
pub(crate) struct Language<'a> {
    text: &'a str,
    kind: Option<Kind>,
    code: Option<Vec<Range<usize>>>,
}

impl<'a> Language<'a> {
    pub(crate) fn of(text: &'a str, path: Option<&str>) -> Self {
        let extension = path
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let kind = match extension.as_deref() {
            Some("ts" | "mts" | "cts") => Some(Kind::Script(false)),
            Some("js" | "mjs" | "cjs" | "jsx" | "tsx") => Some(Kind::Script(true)),
            Some("py" | "pyi") => Some(Kind::Python),
            Some("go") => Some(Kind::Go),
            _ => None,
        };
        Self {
            text,
            kind,
            code: None,
        }
    }

    /// Whether the byte at `at` certainly stands in code, outside every comment and text.
    pub(crate) fn is_code(&mut self, at: usize) -> bool {
        let (text, kind) = (self.text, self.kind);
        let code = self
            .code
            .get_or_insert_with(|| kind.map_or_else(Vec::new, |kind| code_in(text, kind)));
        let after = code.partition_point(|range| range.start <= at);
        after > 0 && at < code[after - 1].end
    }
}

/// Why reading ends before the end of the file.
enum Halt {
    /// What follows can't be told apart; everything in front of it was read well.
    Here,
    /// Something was read wrongly, and nobody knows since where.
    Everywhere,
}

/// What stands in front of a `/` or a `<`, as far as it decides what that means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    /// A name, a number, a text: `/` divides.
    Operand,
    /// An operator, a keyword, the start: `/` opens a pattern, `<` opens markup.
    Operator,
    /// `)`, `}`, `++`: it can be both.
    Either,
}

/// Words after which a new expression starts.
const KEYWORDS: &[&[u8]] = &[
    b"return",
    b"typeof",
    b"case",
    b"in",
    b"of",
    b"delete",
    b"void",
    b"throw",
    b"new",
    b"else",
    b"do",
    b"instanceof",
    b"await",
    b"yield",
    b"default",
    b"extends",
];

struct Reader<'a> {
    bytes: &'a [u8],
    kind: Kind,
    at: usize,
    /// Where the code that is being read began.
    code_from: usize,
    code: Vec<Range<usize>>,
    /// The brackets that are open; `$` stands for the `${` of a template.
    open: Vec<u8>,
    before: Before,
}

fn code_in(text: &str, kind: Kind) -> Vec<Range<usize>> {
    let mut reader = Reader {
        bytes: text.as_bytes(),
        kind,
        at: 0,
        code_from: 0,
        code: Vec::new(),
        open: Vec::new(),
        before: Before::Operator,
    };
    let is_read = match reader.read() {
        Ok(()) => reader.open.is_empty(),
        Err(Halt::Here) => true,
        Err(Halt::Everywhere) => false,
    };
    if !is_read {
        return Vec::new();
    }
    reader.code.push(reader.code_from..reader.at);
    reader.code
}

impl Reader<'_> {
    fn read(&mut self) -> Result<(), Halt> {
        let is_script = matches!(self.kind, Kind::Script(_));
        let has_slash_comments = self.kind != Kind::Python;
        while let Some(&byte) = self.bytes.get(self.at) {
            let next = self.bytes.get(self.at + 1).copied();
            match byte {
                b'"' | b'\'' => self.quoted(byte)?,
                b'`' if is_script => {
                    self.code.push(self.code_from..self.at);
                    self.template(self.at + 1)?;
                }
                b'`' if self.kind == Kind::Go => {
                    let end = self.find(b"`", self.at + 1)?;
                    self.skip_to(end, Before::Operand);
                }
                b'/' if has_slash_comments && next == Some(b'/') => self.skip_line(),
                b'/' if has_slash_comments && next == Some(b'*') => {
                    let end = self.find(b"*/", self.at + 2)?;
                    self.skip_to(end, self.before);
                }
                b'/' if is_script => self.slash()?,
                b'#' if self.kind == Kind::Python => self.skip_line(),
                b'#' if self.at == 0 && next == Some(b'!') => self.skip_line(),
                b'<' if is_script => self.less_than(next)?,
                // Settings in front of the code, or another language.
                b'#' if next.is_none_or(|b| !is_in_word(b)) => return Err(Halt::Everywhere),
                b'-' if self.bytes[self.at..].starts_with(b"---") => {
                    return Err(Halt::Everywhere);
                }
                b'\\' if self.kind == Kind::Python && matches!(next, Some(b'\n' | b'\r')) => {
                    self.at += 2;
                }
                b'\\' | b'`' => return Err(Halt::Everywhere),
                b'$' | b'?' if self.kind == Kind::Python => return Err(Halt::Everywhere),
                b'(' | b'[' | b'{' => {
                    self.open.push(byte);
                    self.step(1, Before::Operator);
                }
                b')' | b']' | b'}' => self.close(byte)?,
                b'+' | b'-' if next == Some(byte) => self.step(2, Before::Either),
                b'.' => self.step(1, Before::Either),
                // `key!` in TypeScript, but not a `!` that opens the next line.
                b'!' if next != Some(b'=') && self.is_behind_a_value() => self.at += 1,
                _ if byte.is_ascii_whitespace() => self.at += 1,
                _ if is_in_word(byte) => self.word(),
                _ => self.step(1, Before::Operator),
            }
        }
        Ok(())
    }

    fn is_behind_a_value(&self) -> bool {
        let before = self.at.checked_sub(1).map(|i| self.bytes[i]);
        before.is_some_and(|b| is_in_word(b) || matches!(b, b')' | b']'))
    }

    fn step(&mut self, len: usize, before: Before) {
        self.at += len;
        self.before = before;
    }

    /// What stands between here and `end` is no code.
    fn skip_to(&mut self, end: usize, before: Before) {
        self.code.push(self.code_from..self.at);
        self.code_from = end;
        self.at = end;
        self.before = before;
    }

    fn skip_line(&mut self) {
        let rest = &self.bytes[self.at..];
        let len = rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());
        self.skip_to(self.at + len, self.before);
    }

    /// Where the next `closer` from `from` on ends.
    fn find(&self, closer: &[u8], from: usize) -> Result<usize, Halt> {
        self.bytes
            .get(from..)
            .and_then(|rest| rest.windows(closer.len()).position(|w| w == closer))
            .map(|i| from + i + closer.len())
            .ok_or(Halt::Everywhere)
    }

    fn quoted(&mut self, quote: u8) -> Result<(), Halt> {
        let is_long =
            self.kind == Kind::Python && self.bytes[self.at..].starts_with(&[quote, quote, quote]);
        let from = self.at + if is_long { 3 } else { 1 };
        let mut i = from;
        let end = loop {
            match self.bytes.get(i) {
                Some(b'\\') if self.bytes[i..].starts_with(b"\\\r\n") => i += 3,
                Some(b'\\') => i += 2,
                Some(b'\n' | b'\r') if !is_long => return Err(Halt::Everywhere),
                Some(b) if *b == quote => {
                    if !is_long {
                        break i + 1;
                    }
                    if self.bytes[i..].starts_with(&[quote, quote, quote]) {
                        break i + 3;
                    }
                    i += 1;
                }
                Some(_) => i += 1,
                None => return Err(Halt::Everywhere),
            }
        };
        // A quote inside the braces of an f-string does not close it in newer versions of Python.
        let content = &self.bytes[from..end];
        let count = |brace: u8| content.iter().filter(|b| **b == brace).count();
        let prefix = &self.bytes[self.at.saturating_sub(2)..self.at];
        let is_f_string =
            self.kind == Kind::Python && prefix.iter().any(|b| b.eq_ignore_ascii_case(&b'f'));
        if is_f_string && count(b'{') != count(b'}') {
            return Err(Halt::Everywhere);
        }
        self.skip_to(end, Before::Operand);
        Ok(())
    }

    /// The text of a template from `from` up to its end or to the next `${`.
    fn template(&mut self, from: usize) -> Result<(), Halt> {
        let mut i = from;
        loop {
            match self.bytes.get(i) {
                Some(b'\\') => i += 2,
                Some(b'`') => {
                    self.at = i + 1;
                    self.before = Before::Operand;
                    break;
                }
                Some(b'$') if self.bytes.get(i + 1) == Some(&b'{') => {
                    self.open.push(b'$');
                    self.at = i + 2;
                    self.before = Before::Operator;
                    break;
                }
                Some(_) => i += 1,
                None => return Err(Halt::Everywhere),
            }
        }
        self.code_from = self.at;
        Ok(())
    }

    fn slash(&mut self) -> Result<(), Halt> {
        let rest = &self.bytes[self.at + 1..];
        match self.before {
            Before::Operand => self.step(1, Before::Operator),
            // Whether it divides or opens a pattern makes no difference when nothing on the line
            // could be read in two ways.
            Before::Either => {
                let mut line = rest.iter().take_while(|b| **b != b'\n');
                if line.any(|b| b"'\"`/".contains(b)) {
                    return Err(Halt::Here);
                }
                self.step(1, Before::Operator);
            }
            Before::Operator => {
                let mut in_class = false;
                let mut i = 0;
                loop {
                    match rest.get(i) {
                        Some(b'\n') | None => return Err(Halt::Everywhere),
                        Some(b'\\') => i += 1,
                        Some(b'[') => in_class = true,
                        Some(b']') => in_class = false,
                        Some(b'/') if !in_class => break,
                        Some(_) => {}
                    }
                    i += 1;
                }
                self.skip_to(self.at + 1 + i + 1, Before::Operand);
            }
        }
        Ok(())
    }

    fn less_than(&mut self, next: Option<u8>) -> Result<(), Halt> {
        let opens_a_tag = next.is_some_and(|b| b == b'>' || is_in_word(b));
        if matches!(next, Some(b'!' | b'?' | b'%')) {
            return Err(Halt::Everywhere);
        }
        // The text between tags needs no quotes, and its comments look different.
        if self.kind == Kind::Script(true) && self.before != Before::Operand && opens_a_tag {
            return Err(Halt::Here);
        }
        self.step(1, Before::Operator);
        Ok(())
    }

    fn close(&mut self, bracket: u8) -> Result<(), Halt> {
        match (self.open.pop(), bracket) {
            (Some(b'$'), b'}') => {
                self.code.push(self.code_from..self.at);
                return self.template(self.at + 1);
            }
            (Some(b'['), b']') => self.step(1, Before::Operand),
            (Some(b'('), b')') | (Some(b'{'), b'}') => self.step(1, Before::Either),
            _ => return Err(Halt::Everywhere),
        }
        Ok(())
    }

    fn word(&mut self) {
        let from = self.at;
        while self.bytes.get(self.at).is_some_and(|b| is_in_word(*b)) {
            self.at += 1;
        }
        let is_member = from > 0 && self.bytes[from - 1] == b'.';
        let is_keyword = !is_member && KEYWORDS.contains(&&self.bytes[from..self.at]);
        self.before = if is_keyword {
            Before::Operator
        } else {
            Before::Operand
        };
    }
}

fn is_in_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || !byte.is_ascii()
}
