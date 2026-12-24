//! A source file split into code and the rest: comments and string literals masked out of the
//! code, and the string literals listed with their positions. Built from the syntax
//! highlighter's spans ([`crate::extract::highlight`]), so a pattern rule matches code tokens
//! only, never a comment or a string that merely mentions what it looks for.

use std::ops::Range;

use crate::extract::highlight::{
    highlight_lang_for_path, highlight_with_clock, line_ranges, past_structural_guard,
    HighlightStatus, TokenClass,
};
use crate::extract::highlight_budget::{BudgetKind, HighlightBudget};
use crate::extract::nesting::{MAX_HIGHLIGHT_LINE_BYTES, MAX_HIGHLIGHT_NESTING};

/// One string literal: its byte range in the file (quotes included, as the highlighter spans
/// it) and its text without the quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringLit {
    pub range: Range<usize>,
    pub text: String,
}

/// A file read as code tokens.
#[derive(Debug, Clone)]
pub struct CodeView<'a> {
    pub path: &'a str,
    pub content: &'a str,
    /// The file with every comment and string byte replaced by a space (newlines kept), so an
    /// offset into `code` is the same offset into `content`, on the same line.
    pub code: String,
    /// Every string literal, in file order. A literal that spans lines is one entry per line,
    /// as the highlighter splits it.
    pub strings: Vec<StringLit>,
    line_starts: Vec<usize>,
}

/// Why a file gave no [`CodeView`] (#1023). A rule that wanted the file turns it into a Not
/// assessed row with [`Unread::reason`], never into silence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// No highlighter grammar for the file's type.
    NoGrammar,
    /// Nested deeper or with a longer line than the highlighter reads, whatever the budget.
    PastStructuralGuard,
    /// The highlight ran past the run's highlight budget.
    OverBudget(HighlightBudget),
    /// The highlighter failed on the file.
    HighlighterFailed,
}

impl Unread {
    /// The reason in plain words, for a Not assessed row: "it took longer to read than the Batch
    /// highlight budget per file (5 seconds) allows".
    pub fn reason(&self) -> String {
        match self {
            Unread::NoGrammar => "the highlighter has no grammar for this file type".to_string(),
            Unread::PastStructuralGuard => format!(
                "it is nested deeper than {MAX_HIGHLIGHT_NESTING} brackets or has a line longer \
                 than {MAX_HIGHLIGHT_LINE_BYTES} bytes, which the highlighter does not read"
            ),
            Unread::OverBudget(budget) => match budget.kind() {
                BudgetKind::Batch => format!(
                    "it took longer to read than {} allows (raise it in Settings, This project, \
                     Limits)",
                    budget.describe()
                ),
                BudgetKind::WriteTimeGate => {
                    format!("it took longer to read than {} allows", budget.describe())
                }
            },
            Unread::HighlighterFailed => "the highlighter could not read it".to_string(),
        }
    }
}

impl<'a> CodeView<'a> {
    /// [`CodeView::read`] within a ten-minute budget: what this crate's tests read with, so a
    /// test about what a rule reads never depends on how busy the machine is (#1009).
    #[cfg(test)]
    pub fn new(path: &'a str, content: &'a str) -> Option<Self> {
        Self::read(path, content, &HighlightBudget::unhurried()).ok()
    }

    /// Read `content` as code tokens within `budget`. `Err` names why the file could not be
    /// read: the caller then reads nothing from it, never guesses, and says so.
    pub fn read(path: &'a str, content: &'a str, budget: &HighlightBudget) -> Result<Self, Unread> {
        let lang = highlight_lang_for_path(path).ok_or(Unread::NoGrammar)?;
        if past_structural_guard(lang, content) {
            return Err(Unread::PastStructuralGuard);
        }
        let highlighted =
            highlight_with_clock(Some(lang), content, budget.per_file(), budget.clock());
        match highlighted.status {
            HighlightStatus::Highlighted => {}
            HighlightStatus::Skipped => return Err(Unread::OverBudget(*budget)),
            HighlightStatus::Plain => return Err(Unread::HighlighterFailed),
        }
        let ranges = line_ranges(content);
        let mut masked = content.as_bytes().to_vec();
        let mut strings = Vec::new();
        for (spans, line) in highlighted.lines.iter().zip(&ranges) {
            for (class, span) in spans {
                let absolute = line.start + span.start..line.start + span.end;
                match class {
                    TokenClass::Comment => {}
                    TokenClass::String => {
                        let text = content.get(absolute.clone()).unwrap_or_default();
                        strings.push(StringLit {
                            range: absolute.clone(),
                            text: unquote(text).to_string(),
                        });
                    }
                    _ => continue,
                }
                for byte in &mut masked[absolute] {
                    if *byte != b'\n' {
                        *byte = b' ';
                    }
                }
            }
        }
        // Masking replaced whole spans, which the highlighter cuts on character boundaries, so
        // the bytes are still UTF-8; a lossy read is only a guard.
        let code = String::from_utf8(masked)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        let line_starts = std::iter::once(0)
            .chain(
                content
                    .bytes()
                    .enumerate()
                    .filter(|(_, b)| *b == b'\n')
                    .map(|(i, _)| i + 1),
            )
            .collect();
        Ok(CodeView {
            path,
            content,
            code,
            strings,
            line_starts,
        })
    }

    /// The 1-based line of a byte offset.
    pub fn line_of(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|start| *start <= offset)
    }

    /// Every whole-word occurrence of `word` in the code (never in a comment or a string), as
    /// byte offsets.
    pub fn word_offsets(&self, word: &str) -> Vec<usize> {
        self.code
            .match_indices(word)
            .map(|(at, _)| at)
            .filter(|at| word_boundary(&self.code, *at, at + word.len()))
            .collect()
    }

    /// The offset of the parenthesis that closes the one opening at `open`, counted on code
    /// tokens only. `None` when it never closes.
    pub fn closing_paren(&self, open: usize) -> Option<usize> {
        let bytes = self.code.as_bytes();
        let mut depth = 0usize;
        for (i, b) in bytes.iter().enumerate().skip(open) {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The nearest parenthesis before `at` that is still open at `at`, counted on code tokens.
    pub fn enclosing_paren(&self, at: usize) -> Option<usize> {
        let bytes = self.code.as_bytes();
        let mut depth = 0usize;
        for i in (0..at.min(bytes.len())).rev() {
            match bytes[i] {
                b')' => depth += 1,
                b'(' if depth == 0 => return Some(i),
                b'(' => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// The string literals that start inside `range`.
    pub fn strings_in(&self, range: Range<usize>) -> impl Iterator<Item = &StringLit> {
        self.strings
            .iter()
            .filter(move |s| range.contains(&s.range.start))
    }

    /// The identifiers in the code inside `range`, each once, in order.
    pub fn identifiers_in(&self, range: Range<usize>) -> Vec<&str> {
        let text = self.code.get(range).unwrap_or_default();
        let mut out: Vec<&str> = Vec::new();
        for word in text.split(|c: char| !is_ident_char(c)) {
            let starts_like_an_identifier = word
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$');
            if starts_like_an_identifier && !out.contains(&word) {
                out.push(word);
            }
        }
        out
    }

    /// The initializer of a same-file `const`, `let` or `var` binding of `name`: the code from
    /// after its `=` to the end of the statement (a `;` or the end of the line, outside any
    /// bracket). The first binding in the file wins. `None` when the file binds no such name.
    pub fn initializer_of(&self, name: &str) -> Option<Range<usize>> {
        let bytes = self.code.as_bytes();
        for at in self.word_offsets(name) {
            let before = self.code[..at].trim_end();
            let declared = ["const", "let", "var"].iter().any(|kw| {
                before.ends_with(kw) && word_boundary(before, before.len() - kw.len(), before.len())
            });
            if !declared {
                continue;
            }
            let Some(eq) = binding_equals(bytes, at + name.len()) else {
                continue;
            };
            let start = eq + 1;
            return Some(start..statement_end(bytes, start));
        }
        None
    }
}

/// The `=` of a binding whose name ends at `from`: right after the name, or after a type
/// annotation (`: Type`). The annotation may hold brackets and span lines inside them
/// (`GetServerSideProps<{\n  repo: Repo;\n}>`) and arrows (`() => void`); the `=` may open the
/// next line. `None` when the name is not followed by `=` or `:`, when a `;` comes first, or a
/// line end outside every bracket ends an annotation (no initializer), or for `==`.
fn binding_equals(bytes: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut annotated = false;
    let mut i = from;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'=' if bytes.get(i + 1) == Some(&b'>') => i += 1, // an arrow in a type
            b'=' if depth == 0 => {
                return (bytes.get(i + 1) != Some(&b'=')).then_some(i);
            }
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' | b'>' => depth = depth.checked_sub(1)?,
            b':' => annotated = true,
            b';' if depth == 0 => return None,
            b'\n' if annotated && depth == 0 => return None,
            b if b.is_ascii_whitespace() => {}
            _ if !annotated => return None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// The end of the statement that starts at `start`: the first `;`, or the first line end with
/// content before it, outside any bracket.
pub fn statement_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0i32;
    let mut seen = false;
    for (i, b) in bytes.iter().enumerate().skip(start) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth < 0 {
                    return i;
                }
            }
            b';' if depth == 0 => return i,
            b'\n' if depth == 0 && seen => return i,
            b if !b.is_ascii_whitespace() => seen = true,
            _ => {}
        }
    }
    bytes.len()
}

/// Whether `c` can be part of a JavaScript identifier (ASCII and Unicode letters and digits,
/// `_` and `$`).
pub fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Whether `text[start..end]` is a whole word: no identifier character on either side.
pub fn word_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(is_ident_char) && !after.is_some_and(is_ident_char)
}

/// A string literal's text without its quotes (`"x"`, `'x'`, `` `x` ``).
fn unquote(text: &str) -> &str {
    let t = text.trim();
    let quote = |c: char| c == '"' || c == '\'' || c == '`';
    t.strip_prefix(quote)
        .map(|rest| rest.strip_suffix(quote).unwrap_or(rest))
        .unwrap_or(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::highlight::{HighlightClock, DEFAULT_BUDGET, STEPS_TAKEN};
    use std::time::Duration;

    fn view<'a>(path: &'a str, content: &'a str) -> CodeView<'a> {
        CodeView::new(path, content).expect("the highlighter reads it")
    }

    #[test]
    fn comments_and_strings_are_masked_out_of_the_code() {
        let src = "// dangerouslyAllowBrowser\nconst a = \"dangerouslyAllowBrowser\";\nb({ dangerouslyAllowBrowser: true });\n";
        let v = view("a.ts", src);
        let hits = v.word_offsets("dangerouslyAllowBrowser");
        assert_eq!(hits.len(), 1, "{:?}", v.code);
        assert_eq!(v.line_of(hits[0]), 3);
        assert_eq!(v.code.len(), src.len());
        assert!(v
            .strings
            .iter()
            .any(|s| s.text == "dangerouslyAllowBrowser"));
    }

    #[test]
    fn parentheses_inside_strings_do_not_count() {
        let src = "fetch(\"a)\", { b: (1) }) + 1";
        let v = view("a.js", src);
        let close = v.closing_paren(5).unwrap();
        assert_eq!(&src[close..], ") + 1");
        assert_eq!(v.enclosing_paren(src.find("b:").unwrap()), Some(5));
    }

    #[test]
    fn a_same_file_binding_resolves_to_its_initializer() {
        let src =
            "const URL: string = \"https://x\";\nlet headers = {\n  a: 1,\n};\nif (URL == 2) {}\n";
        let v = view("a.ts", src);
        let url = v.initializer_of("URL").unwrap();
        assert!(src[url].contains("https://x"));
        let headers = v.initializer_of("headers").unwrap();
        assert!(src[headers].contains("a: 1"));
        assert_eq!(v.initializer_of("missing"), None);
    }

    #[test]
    fn the_enclosing_parenthesis_skips_closed_pairs_before_the_offset() {
        let src = "f(a, g(b), h(), c)";
        let v = view("a.js", src);
        assert_eq!(v.enclosing_paren(src.find('c').unwrap()), Some(1));
        assert_eq!(v.enclosing_paren(src.find('b').unwrap()), Some(6));
        assert_eq!(v.enclosing_paren(0), None);
    }

    #[test]
    fn identifiers_are_listed_once_and_numbers_are_not_identifiers() {
        let src = "f(_key, $env, 1x, plain, plain, 2)";
        let v = view("a.js", src);
        assert_eq!(
            v.identifiers_in(0..src.len()),
            vec!["f", "_key", "$env", "plain"]
        );
        assert!(v.identifiers_in(0..src.len() + 1).is_empty());
    }

    #[test]
    fn the_initializer_is_exactly_the_bound_value() {
        let src = "const URL: string = \"https://x\";\nlet headers = {\n  a: 1,\n};\n";
        let v = view("a.ts", src);
        assert_eq!(
            &src[v.initializer_of("URL").unwrap()].trim(),
            &"\"https://x\""
        );
        assert_eq!(
            &src[v.initializer_of("headers").unwrap()].trim(),
            &"{\n  a: 1,\n}"
        );
    }

    #[test]
    fn a_use_before_the_binding_is_not_a_binding() {
        let src = "KEY;\nconst KEY = \"a\";\n";
        let v = view("a.ts", src);
        assert_eq!(&src[v.initializer_of("KEY").unwrap()].trim(), &"\"a\"");
    }

    #[test]
    fn the_equals_sign_may_open_the_next_line() {
        let src = "const KEY\n  = \"a\";\n";
        let v = view("a.ts", src);
        assert_eq!(&src[v.initializer_of("KEY").unwrap()].trim(), &"\"a\"");
    }

    #[test]
    fn a_declaration_without_a_value_has_no_initializer() {
        let src = "let token;\ntoken = \"a\";\n";
        let v = view("a.ts", src);
        assert_eq!(v.initializer_of("token"), None);
        // No `;`: the next statement's `=` is not this binding's.
        for src in [
            "let token\nexport const a = 1;\n",
            "let token: string\nother = 1;\n",
            "let token: string; token = \"a\";\n",
            "const token == other;\n",
            "let token: string",
        ] {
            assert_eq!(view("a.ts", src).initializer_of("token"), None, "{src}");
        }
    }

    /// A type annotation with brackets, lines inside them and arrows is skipped to its `=`.
    #[test]
    fn a_type_annotation_is_skipped_whole() {
        for (src, value) in [
            ("const p: P<{ a: B }> = load();\n", "load()"),
            ("const p: P<{\n  a: B;\n}> = load();\n", "load()"),
            ("const f: (x: number) => void = run;\n", "run"),
            ("const m: Map<string, () => X> = new Map();\n", "new Map()"),
            ("const g: <T = string>() => T = make;\n", "make"),
        ] {
            let v = view("a.ts", src);
            let name = &src[6..7];
            assert_eq!(
                &src[v.initializer_of(name).unwrap()].trim(),
                &value,
                "{src}"
            );
        }
    }

    /// Where a statement ends, from just after its `=`: the index returned, on each shape.
    #[test]
    fn a_statement_ends_at_its_semicolon_or_line_end_outside_brackets() {
        let end = |text: &str| statement_end(text.as_bytes(), 0);
        // A `;` ends it; one inside brackets does not.
        assert_eq!(end(" \"a\";\nnext"), 4);
        assert_eq!(end(" f(a; b);"), 8);
        // A line end ends it once the value has started, not before.
        assert_eq!(end(" 1\nnext"), 2);
        assert_eq!(end(" \n 1\nnext"), 4);
        // A bracket spanning lines holds the statement open until it closes.
        assert_eq!(end(" {\n a: 1,\n}\nnext"), 11);
        // A closing bracket the statement did not open ends it (a binding inside a call).
        assert_eq!(end(" 1)"), 2);
        // No end: the rest of the file.
        assert_eq!(end(" 1"), 2);
    }

    #[test]
    fn every_quote_kind_is_taken_off() {
        assert_eq!(unquote("\"x\""), "x");
        assert_eq!(unquote("'x'"), "x");
        assert_eq!(unquote("`x`"), "x");
        assert_eq!(unquote(" x "), "x");
    }

    #[test]
    fn a_highlight_skipped_over_its_budget_gives_no_view_and_says_why() {
        // The budget path alone (#1009, #1023): a zero budget skips the highlight, and a skipped
        // highlight gives no view but the reason, which names the budget.
        let src = "const a = f(\"x\");\n";
        let zero = HighlightBudget::batch(Duration::ZERO);
        let why = CodeView::read("a.ts", src, &zero).expect_err("over the budget");
        assert_eq!(why, Unread::OverBudget(zero));
        assert_eq!(
            why.reason(),
            "it took longer to read than the Batch highlight budget per file (0 seconds) allows \
             (raise it in Settings, This project, Limits)"
        );
        // The same file within a budget it does not reach is read.
        assert!(CodeView::read("a.ts", src, &HighlightBudget::unhurried()).is_ok());
    }

    /// The steps a [`HighlightClock::PerStep`] highlight of `src` takes: a work count.
    fn steps_to_highlight(path: &str, src: &str) -> u32 {
        let before = STEPS_TAKEN.with(std::cell::Cell::get);
        let h = highlight_with_clock(
            highlight_lang_for_path(path),
            src,
            Duration::MAX,
            HighlightClock::PerStep(Duration::ZERO),
        );
        assert_eq!(h.status, HighlightStatus::Highlighted);
        u32::try_from(STEPS_TAKEN.with(std::cell::Cell::get) - before).unwrap()
    }

    /// #1023, the PO's test: a file that takes about one second to highlight is read in a batch
    /// run (the setting's default, 5 seconds) and skipped in the code viewer (250 ms). The time
    /// is a work count: each highlight step is charged a fixed share of one second.
    #[test]
    fn a_file_that_takes_one_second_is_read_in_a_batch_run_and_skipped_in_the_viewer() {
        let src = "// a client\nconst client = new OpenAI({ dangerouslyAllowBrowser: true });\n\
                   export function ask(q: string) {\n  return client.chat(q);\n}\n";
        let steps = steps_to_highlight("a.ts", src);
        assert!(steps > 10, "{steps} steps is too few to share a second");
        let one_second = HighlightClock::PerStep(Duration::from_secs(1) / steps);
        // The code viewer's budget.
        let viewer = highlight_with_clock(
            highlight_lang_for_path("a.ts"),
            src,
            DEFAULT_BUDGET,
            one_second,
        );
        assert_eq!(viewer.status, HighlightStatus::Skipped);
        // A batch run's budget, at the setting's default.
        let batch = HighlightBudget::batch(Duration::from_secs(5)).with_clock(one_second);
        let view = CodeView::read("a.ts", src, &batch).expect("read in the batch run");
        assert_eq!(view.word_offsets("dangerouslyAllowBrowser").len(), 1);
        // And at a batch budget under one second, the same file is not read, and says why.
        let short = HighlightBudget::batch(Duration::from_millis(900)).with_clock(one_second);
        assert_eq!(
            CodeView::read("a.ts", src, &short).expect_err("over 900 ms"),
            Unread::OverBudget(short)
        );
    }

    #[test]
    fn every_reason_a_file_is_not_read_is_plain() {
        assert_eq!(
            CodeView::read("README.md", "fetch()", &HighlightBudget::unhurried())
                .expect_err("no grammar"),
            Unread::NoGrammar
        );
        let deep = format!("const a = {}0{};\n", "[".repeat(1_200), "]".repeat(1_200));
        let why = CodeView::read("a.js", &deep, &HighlightBudget::unhurried())
            .expect_err("past the guard");
        assert_eq!(why, Unread::PastStructuralGuard);
        assert!(
            why.reason().contains("nested deeper than 1000 brackets"),
            "{}",
            why.reason()
        );
        assert_eq!(
            Unread::HighlighterFailed.reason(),
            "the highlighter could not read it"
        );
        assert_eq!(
            Unread::NoGrammar.reason(),
            "the highlighter has no grammar for this file type"
        );
    }

    #[test]
    fn a_file_without_a_grammar_gives_no_view() {
        assert!(CodeView::new("README.md", "fetch()").is_none());
    }
}
