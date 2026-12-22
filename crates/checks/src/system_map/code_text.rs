//! The text of a code file with its comments blanked and its strings marked, for the few signs that
//! are read from the text itself. No code is judged here: a sign only says that something is there
//! that no reader follows.

/// The text of a file, sign by sign.
pub(super) struct CodeText {
    pub chars: Vec<char>,
    /// Whether the sign is part of a string, its quotes included.
    pub quoted: Vec<bool>,
    /// Where each line after the first begins.
    lines: Vec<usize>,
}

/// What the lexer is inside of. The code in `${...}` counts its brackets.
enum Inside {
    Template,
    Hole(usize),
}

impl CodeText {
    pub(super) fn read(text: &str, python: bool) -> Self {
        let mut out = CodeText {
            chars: text.chars().collect(),
            quoted: Vec::new(),
            lines: Vec::new(),
        };
        out.quoted = vec![false; out.chars.len()];
        let ends = out.chars.iter().enumerate().filter(|(_, c)| **c == '\n');
        out.lines = ends.map(|(i, _)| i + 1).collect();
        if python {
            out.python();
        } else {
            out.ecma();
        }
        out
    }

    fn starts(&self, at: usize, with: &str) -> bool {
        with.chars()
            .enumerate()
            .all(|(i, c)| self.chars.get(at + i) == Some(&c))
    }

    /// Blank what lies in `from..to` and keep its lines.
    fn blank(&mut self, from: usize, to: usize) {
        for c in &mut self.chars[from..to] {
            if *c != '\n' {
                *c = ' ';
            }
        }
    }

    fn line_end(&self, from: usize) -> usize {
        let rest = self.chars[from..].iter().position(|c| *c == '\n');
        rest.map_or(self.chars.len(), |i| from + i)
    }

    /// The end of the string that `quote` opens at `from`. Without `many`, the line ends it too.
    fn string(&mut self, from: usize, quote: &str, many: bool) -> usize {
        let width = quote.chars().count();
        let mut at = from + width;
        while at < self.chars.len() {
            if self.starts(at, quote) {
                at += width;
                break;
            }
            match self.chars[at] {
                '\\' => at += 1,
                '\n' if !many => break,
                _ => {}
            }
            at += 1;
        }
        let end = at.min(self.chars.len());
        self.quoted[from..end].fill(true);
        end
    }

    fn python(&mut self) {
        let mut at = 0;
        while let Some(&c) = self.chars.get(at) {
            at = match c {
                '#' => {
                    let end = self.line_end(at);
                    self.blank(at, end);
                    end
                }
                '\'' | '"' => {
                    let three: String = [c, c, c].iter().collect();
                    if self.starts(at, &three) {
                        self.string(at, &three, true)
                    } else {
                        self.string(at, &c.to_string(), false)
                    }
                }
                _ => at + 1,
            };
        }
    }

    fn ecma(&mut self) {
        let mut inside: Vec<Inside> = Vec::new();
        // The last sign of the code, which tells a regular expression from a division.
        let mut last = '(';
        let mut at = 0;
        while let Some(&c) = self.chars.get(at) {
            if let Some(Inside::Template) = inside.last() {
                if self.starts(at, "${") {
                    inside.push(Inside::Hole(0));
                    last = '(';
                    at += 2;
                    continue;
                }
                self.quoted[at] = true;
                if c == '\\' {
                    at += 1;
                    if let Some(next) = self.quoted.get_mut(at) {
                        *next = true;
                    }
                } else if c == '`' {
                    inside.pop();
                }
                at += 1;
                continue;
            }
            at = match c {
                '/' if self.starts(at, "//") => {
                    let end = self.line_end(at);
                    self.blank(at, end);
                    end
                }
                '/' if self.starts(at, "/*") => {
                    let mut end = at + 2;
                    while end < self.chars.len() && !self.starts(end, "*/") {
                        end += 1;
                    }
                    let end = (end + 2).min(self.chars.len());
                    self.blank(at, end);
                    end
                }
                '/' if "(,=:[!&|?{};".contains(last) => self.string(at, "/", false),
                '\'' | '"' => self.string(at, &c.to_string(), false),
                '`' => {
                    self.quoted[at] = true;
                    inside.push(Inside::Template);
                    at + 1
                }
                '{' | '}' => {
                    if let Some(Inside::Hole(open)) = inside.last_mut() {
                        if c == '{' {
                            *open += 1;
                        } else if *open == 0 {
                            inside.pop();
                        } else {
                            *open -= 1;
                        }
                    }
                    at + 1
                }
                _ => at + 1,
            };
            if !c.is_whitespace() {
                last = c;
            }
        }
    }

    /// Where `sign` stands, in a string or outside of all.
    pub(super) fn find<'a>(
        &'a self,
        sign: &'a str,
        quoted: bool,
    ) -> impl Iterator<Item = usize> + 'a {
        (0..self.chars.len()).filter(move |at| {
            self.quoted[*at] == quoted
                && (sign.chars().enumerate()).all(|(i, c)| {
                    self.chars
                        .get(at + i)
                        .is_some_and(|x| x.eq_ignore_ascii_case(&c))
                })
        })
    }

    /// The next sign at or after `at` that is no space.
    pub(super) fn next(&self, at: usize) -> usize {
        let rest = self.chars.iter().skip(at);
        at + rest.take_while(|c| c.is_whitespace()).count()
    }

    pub(super) fn line(&self, at: usize) -> u32 {
        let above = self.lines.partition_point(|start| *start <= at);
        u32::try_from(above + 1).unwrap_or(u32::MAX)
    }
}
