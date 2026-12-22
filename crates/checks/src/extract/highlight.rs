//! Server-side syntax highlighting for the in-app code viewer
//! (`docs/design` / `WORK_ORDER_REVIEW_SPEED.md` A.3).
//!
//! The viewer receives render-ready lines, not a parse job: this module turns a source string
//! into, per line, a list of `(TokenClass, byte range within the line)` spans from a fixed set of
//! ten classes. Text outside every span is plain.
//!
//! # Languages
//!
//! | Language | Highlighter |
//! |---|---|
//! | Rust, TypeScript, TSX, JavaScript, Python | `tree-sitter-highlight` with each grammar's own highlight queries |
//! | SQL (`.sql`) | a hand-written keyword tokenizer ([`sql`]): comments, strings (including `$$` bodies), numbers, keywords, types |
//! | anything else | plain |
//!
//! # The contract: never panic, never delay
//!
//! A source that fails to highlight (a query that does not compile, a parse the highlighter
//! gives up on, anything that panics) yields plain lines with [`HighlightStatus::Plain`].
//!
//! The time budget is enforced three ways, because tree-sitter's cost on pathological input
//! (hundreds of thousands of nested brackets, a multi-megabyte minified line) is super-linear
//! and is spent inside the parse, not between events: (1) a structural pre-guard reports
//! [`HighlightStatus::Skipped`] before any parse for a source nested deeper than
//! [`MAX_HIGHLIGHT_NESTING`] or with a line longer than [`MAX_HIGHLIGHT_LINE_BYTES`]; (2) a
//! watchdog thread flips tree-sitter's cancellation flag when the budget expires, which stops
//! the parse and the query matching; (3) the event loop checks the clock as well. A highlight
//! that takes longer than [`DEFAULT_BUDGET`] (250 ms, not counting the one-time query compile)
//! is abandoned (the one-time query compile is not counted) and reports
//! [`HighlightStatus::Skipped`], so opening a file never waits on a pathological input. Pure
//! and read-only: no filesystem, no process, no network.
//!
//! [`DEFAULT_BUDGET`] is the code viewer's. A checker reads within its run's budget instead
//! ([`super::highlight_budget`], #1023), through [`highlight_with_clock`]. The clock is the wall
//! clock in every real read; [`HighlightClock::PerStep`] charges a fixed time per step with no
//! watchdog, so a test's budget decision is a work count.

use std::ops::Range;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

use super::nesting::{
    longest_line, max_bracket_depth, MAX_HIGHLIGHT_LINE_BYTES, MAX_HIGHLIGHT_NESTING,
};
use super::{lang_for_path, SourceLang};

/// How long a highlight may run before it is abandoned and the file shown plain.
pub const DEFAULT_BUDGET: Duration = Duration::from_millis(250);

/// The ten token classes the viewer styles (`tok-keyword` ... `tok-operator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenClass {
    Keyword,
    String,
    Comment,
    Number,
    Function,
    Type,
    Variable,
    Property,
    Punctuation,
    Operator,
}

impl TokenClass {
    /// All classes, in the order of [`TokenClass::CLASS_NAMES`].
    pub const ALL: [TokenClass; 10] = [
        TokenClass::Keyword,
        TokenClass::String,
        TokenClass::Comment,
        TokenClass::Number,
        TokenClass::Function,
        TokenClass::Type,
        TokenClass::Variable,
        TokenClass::Property,
        TokenClass::Punctuation,
        TokenClass::Operator,
    ];

    /// The class names, indexed by [`TokenClass::index`]. The wire form of a span is its index.
    pub const CLASS_NAMES: [&'static str; 10] = [
        "keyword",
        "string",
        "comment",
        "number",
        "function",
        "type",
        "variable",
        "property",
        "punctuation",
        "operator",
    ];

    /// Stable lower-case name (the CSS class is `tok-<name>`).
    pub fn label(self) -> &'static str {
        Self::CLASS_NAMES[self.index()]
    }

    /// Position in [`TokenClass::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// What the highlighter could do with the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightStatus {
    /// Spans were produced.
    Highlighted,
    /// No highlighter for this language, or it failed: every line is plain.
    Plain,
    /// The highlight ran past its time budget and was abandoned: every line is plain.
    Skipped,
}

/// A highlighted source: one entry in `lines` per line of `source.lines()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlighted {
    /// Per line, non-overlapping spans in increasing order, as byte ranges WITHIN that line
    /// (the line's text excludes its terminator). Empty for a plain line.
    pub lines: Vec<Vec<(TokenClass, Range<usize>)>>,
    pub status: HighlightStatus,
}

/// A language the highlighter knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightLang {
    /// Tree-sitter highlighted.
    Source(SourceLang),
    /// The SQL keyword tokenizer.
    Sql,
}

/// The highlight language for a repo-relative path, by extension; `None` means plain.
pub fn highlight_lang_for_path(path: &str) -> Option<HighlightLang> {
    let is_sql = path
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("sql"));
    if is_sql {
        return Some(HighlightLang::Sql);
    }
    lang_for_path(path).map(HighlightLang::Source)
}

/// Highlight `source` as `lang` within [`DEFAULT_BUDGET`]. Never panics.
pub fn highlight(lang: Option<HighlightLang>, source: &str) -> Highlighted {
    highlight_with_budget(lang, source, DEFAULT_BUDGET)
}

/// [`highlight`] with an explicit time budget (a zero budget always reports `Skipped` for a
/// language that has a highlighter), measured on the wall clock.
pub fn highlight_with_budget(
    lang: Option<HighlightLang>,
    source: &str,
    budget: Duration,
) -> Highlighted {
    highlight_with_clock(lang, source, budget, HighlightClock::Wall)
}

/// How a highlight measures the time it has taken against its budget (#1023).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HighlightClock {
    /// The wall clock, with the watchdog that cancels tree-sitter inside its parse. What every
    /// real read uses.
    #[default]
    Wall,
    /// A fixed time charged for each step of the work (a highlight event, or a SQL token), with
    /// no watchdog: a file takes the same time on any machine, however busy. Tests use it so a
    /// budget decision is a work count, never a wall time.
    PerStep(Duration),
}

/// [`highlight_with_budget`] measured on `clock`. Never panics.
pub fn highlight_with_clock(
    lang: Option<HighlightLang>,
    source: &str,
    budget: Duration,
    clock: HighlightClock,
) -> Highlighted {
    let ranges = line_ranges(source);
    let plain = |status| Highlighted {
        lines: vec![Vec::new(); ranges.len()],
        status,
    };
    let Some(lang) = lang else {
        return plain(HighlightStatus::Plain);
    };
    if past_structural_guard(lang, source) {
        return plain(HighlightStatus::Skipped);
    }
    let spans = std::panic::catch_unwind(AssertUnwindSafe(|| match lang {
        HighlightLang::Source(l) => tree_sitter_spans(l, source, budget, clock),
        HighlightLang::Sql => sql::spans(source, Meter::start(clock), budget),
    }));
    match spans {
        Ok(Ok(spans)) => Highlighted {
            lines: split_into_lines(source, &ranges, spans),
            status: HighlightStatus::Highlighted,
        },
        Ok(Err(Abandon::OverBudget)) => plain(HighlightStatus::Skipped),
        Ok(Err(Abandon::Failed)) | Err(_) => plain(HighlightStatus::Plain),
    }
}

/// Whether `source` is skipped before any parse whatever the budget: nested deeper than
/// [`MAX_HIGHLIGHT_NESTING`] or with a line longer than [`MAX_HIGHLIGHT_LINE_BYTES`]. Only
/// tree-sitter languages have the guard; the SQL tokenizer is linear.
pub fn past_structural_guard(lang: HighlightLang, source: &str) -> bool {
    match lang {
        HighlightLang::Source(l) => {
            max_bracket_depth(l, source) > MAX_HIGHLIGHT_NESTING
                || longest_line(source) > MAX_HIGHLIGHT_LINE_BYTES
        }
        HighlightLang::Sql => false,
    }
}

/// The time a highlight has taken, read on its [`HighlightClock`].
enum Meter {
    Wall(Instant),
    Steps { per_step: Duration, taken: u32 },
}

impl Meter {
    fn start(clock: HighlightClock) -> Self {
        match clock {
            HighlightClock::Wall => Meter::Wall(Instant::now()),
            HighlightClock::PerStep(per_step) => Meter::Steps { per_step, taken: 0 },
        }
    }

    /// Take one step of the work; `true` once the time taken is past `budget`.
    fn past(&mut self, budget: Duration) -> bool {
        match self {
            Meter::Wall(started) => started.elapsed() > budget,
            Meter::Steps { per_step, taken } => {
                *taken = taken.saturating_add(1);
                #[cfg(test)]
                STEPS_TAKEN.with(|n| n.set(n.get() + 1));
                per_step.saturating_mul(*taken) > budget
            }
        }
    }
}

/// Why a highlighter gave up.
enum Abandon {
    OverBudget,
    Failed,
}

/// Absolute-offset spans over the whole source, in increasing, non-overlapping order.
type Spans = Vec<(TokenClass, Range<usize>)>;

/// Byte range of each line of `source`, matching `str::lines()` exactly (terminator and a
/// trailing `\r` excluded; no phantom empty line after a final `\n`).
pub fn line_ranges(source: &str) -> Vec<Range<usize>> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let newline = bytes[start..].iter().position(|b| *b == b'\n');
        let (mut end, next) = match newline {
            Some(i) => (start + i, start + i + 1),
            None => (bytes.len(), bytes.len()),
        };
        if newline.is_some() && end > start && bytes[end - 1] == b'\r' {
            end -= 1;
        }
        out.push(start..end);
        start = next;
    }
    out
}

/// Cut whole-source spans at line boundaries into per-line spans, clamped to char boundaries.
fn split_into_lines(source: &str, ranges: &[Range<usize>], spans: Spans) -> Vec<Spans> {
    let mut lines: Vec<Spans> = vec![Vec::new(); ranges.len()];
    for (class, span) in spans {
        let start = floor_boundary(source, span.start);
        let end = ceil_boundary(source, span.end);
        if start >= end {
            continue;
        }
        // First line whose end is past the span start.
        let first = ranges.partition_point(|r| r.end <= start);
        for (offset, range) in ranges[first..].iter().enumerate() {
            if range.start >= end {
                break;
            }
            let from = start.max(range.start);
            let to = end.min(range.end);
            if from < to {
                lines[first + offset].push((class, from - range.start..to - range.start));
            }
        }
    }
    lines
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

// ---------------------------------------------------------------------------------------------
// tree-sitter
// ---------------------------------------------------------------------------------------------

/// Capture names the highlight queries use that map onto a class, matched by longest dotted
/// prefix (`function.method` falls to `function`). Order is the `Highlight` index space.
const RECOGNIZED: [(&str, Option<TokenClass>); 20] = [
    ("keyword", Some(TokenClass::Keyword)),
    ("string", Some(TokenClass::String)),
    ("escape", Some(TokenClass::String)),
    ("comment", Some(TokenClass::Comment)),
    ("number", Some(TokenClass::Number)),
    ("function", Some(TokenClass::Function)),
    ("type", Some(TokenClass::Type)),
    ("constructor", Some(TokenClass::Type)),
    ("variable", Some(TokenClass::Variable)),
    ("constant", Some(TokenClass::Variable)),
    ("property", Some(TokenClass::Property)),
    ("attribute", Some(TokenClass::Property)),
    ("punctuation", Some(TokenClass::Punctuation)),
    ("operator", Some(TokenClass::Operator)),
    ("label", Some(TokenClass::Variable)),
    ("tag", Some(TokenClass::Keyword)),
    // `true` / `false` / `null` / `None` / numeric literals: split by first character below.
    ("constant.builtin", None),
    // Template substitutions and the like carry their own inner highlights.
    ("embedded", None),
    ("string.special", Some(TokenClass::String)),
    ("variable.builtin", Some(TokenClass::Keyword)),
];

const CONSTANT_BUILTIN: usize = 16;

/// The compiled highlight configuration of one language, built once. `None` when the grammar's
/// queries did not compile (the language then renders plain).
fn config_for(lang: SourceLang) -> Option<&'static HighlightConfiguration> {
    static RUST: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    static TS: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    static TSX: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    static JS: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    static PY: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    let (cell, build): (_, fn() -> Option<HighlightConfiguration>) = match lang {
        SourceLang::Rust => (&RUST, || {
            build_config(
                tree_sitter_rust::LANGUAGE.into(),
                "rust",
                tree_sitter_rust::HIGHLIGHTS_QUERY,
            )
        }),
        SourceLang::TypeScript => (&TS, || {
            build_config(
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                "typescript",
                &[
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY,
                ]
                .join("\n"),
            )
        }),
        SourceLang::Tsx => (&TSX, || {
            build_config(
                tree_sitter_typescript::LANGUAGE_TSX.into(),
                "tsx",
                &[
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY,
                ]
                .join("\n"),
            )
        }),
        SourceLang::JavaScript => (&JS, || {
            build_config(
                tree_sitter_javascript::LANGUAGE.into(),
                "javascript",
                &[
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                ]
                .join("\n"),
            )
        }),
        SourceLang::Python => (&PY, || {
            build_config(
                tree_sitter_python::LANGUAGE.into(),
                "python",
                tree_sitter_python::HIGHLIGHTS_QUERY,
            )
        }),
    };
    let cell: &'static OnceLock<Option<HighlightConfiguration>> = cell;
    cell.get_or_init(build).as_ref()
}

fn build_config(
    language: tree_sitter::Language,
    name: &str,
    highlights: &str,
) -> Option<HighlightConfiguration> {
    let mut config = HighlightConfiguration::new(language, name, highlights, "", "").ok()?;
    let names: Vec<&str> = RECOGNIZED.iter().map(|(n, _)| *n).collect();
    config.configure(&names);
    Some(config)
}

#[cfg(test)]
thread_local! {
    /// The tree-sitter highlights started on this thread: the tests' work count (#994), so "skipped
    /// before any parse" is a count rather than a wall time.
    static PARSES_STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The highlights on this thread that tree-sitter abandoned with its cancel error while the
    /// watchdog's flag was set, as opposed to the event loop's own clock check (#994): the
    /// watchdog test's proof that the flag did the stopping, with no wall time.
    static STOPPED_BY_THE_FLAG: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The steps a [`HighlightClock::PerStep`] highlight took on this thread (#1023): what a
    /// test reads to size a per-step cost so a file takes a chosen time.
    pub(crate) static STEPS_TAKEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn tree_sitter_spans(
    lang: SourceLang,
    source: &str,
    budget: Duration,
    clock: HighlightClock,
) -> Result<Spans, Abandon> {
    #[cfg(test)]
    PARSES_STARTED.with(|n| n.set(n.get() + 1));
    // Compiling a grammar's queries happens once per process and is not the file's cost, so the
    // clock starts after it.
    let config = config_for(lang).ok_or(Abandon::Failed)?;
    let cancel = AtomicUsize::new(0);
    if clock != HighlightClock::Wall {
        // A charged clock is the only judge: no watchdog reads the wall clock behind it.
        return spans_with_cancel(config, source, budget, &cancel, Meter::start(clock));
    }
    let (done, wait) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        // The watchdog: when the budget runs out before the work signals it is done (by
        // dropping `done`), it cancels the parse and query matching tree-sitter is inside.
        let flag = &cancel;
        scope.spawn(move || {
            if wait.recv_timeout(budget) == Err(mpsc::RecvTimeoutError::Timeout) {
                flag.store(1, Ordering::SeqCst);
            }
        });
        let result = spans_with_cancel(config, source, budget, flag, Meter::start(clock));
        drop(done);
        result
    })
}

fn spans_with_cancel(
    config: &HighlightConfiguration,
    source: &str,
    budget: Duration,
    cancel: &AtomicUsize,
    mut meter: Meter,
) -> Result<Spans, Abandon> {
    let abandon = |error: tree_sitter_highlight::Error| {
        if cancel.load(Ordering::SeqCst) != 0 {
            #[cfg(test)]
            if matches!(error, tree_sitter_highlight::Error::Cancelled) {
                STOPPED_BY_THE_FLAG.with(|n| n.set(n.get() + 1));
            }
            #[cfg(not(test))]
            let _ = error;
            Abandon::OverBudget
        } else {
            Abandon::Failed
        }
    };
    let mut highlighter = Highlighter::new();
    let events = highlighter
        .highlight(config, source.as_bytes(), Some(cancel), |_| None)
        .map_err(abandon)?;
    let mut spans: Spans = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for event in events {
        if meter.past(budget) {
            return Err(Abandon::OverBudget);
        }
        match event.map_err(abandon)? {
            HighlightEvent::HighlightStart(h) => stack.push(h.0),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let Some(&top) = stack.last() else { continue };
                let Some(class) = class_of(top, source, start) else {
                    continue;
                };
                spans.push((class, start..end));
            }
        }
    }
    Ok(spans)
}

/// The class of capture `index` for the span starting at `start`.
fn class_of(index: usize, source: &str, start: usize) -> Option<TokenClass> {
    if index == CONSTANT_BUILTIN {
        // `42` is a number; `true`, `null`, `None` read as keywords.
        let first = source.as_bytes().get(start).copied()?;
        return Some(if first.is_ascii_digit() {
            TokenClass::Number
        } else {
            TokenClass::Keyword
        });
    }
    RECOGNIZED.get(index).and_then(|(_, class)| *class)
}

// ---------------------------------------------------------------------------------------------
// SQL
// ---------------------------------------------------------------------------------------------

/// The SQL keyword tokenizer. Hand-written (no regex dependency): comments, single-quoted and
/// dollar-quoted strings, double-quoted identifiers, numbers, keywords, types, operators.
mod sql {
    use super::{Abandon, Meter, Spans, TokenClass};
    use std::time::Duration;

    /// Statements, DDL, clauses and the policy words Supabase RLS findings are about.
    const KEYWORDS: &[&str] = &[
        "select",
        "insert",
        "update",
        "delete",
        "from",
        "where",
        "into",
        "values",
        "set",
        "create",
        "alter",
        "drop",
        "table",
        "view",
        "index",
        "function",
        "trigger",
        "policy",
        "schema",
        "extension",
        "type",
        "grant",
        "revoke",
        "on",
        "to",
        "for",
        "as",
        "with",
        "check",
        "using",
        "enable",
        "disable",
        "row",
        "level",
        "security",
        "force",
        "returns",
        "return",
        "language",
        "security_definer",
        "definer",
        "invoker",
        "begin",
        "end",
        "declare",
        "if",
        "then",
        "else",
        "elsif",
        "loop",
        "execute",
        "perform",
        "and",
        "or",
        "not",
        "in",
        "is",
        "null",
        "true",
        "false",
        "like",
        "ilike",
        "between",
        "exists",
        "join",
        "inner",
        "left",
        "right",
        "full",
        "outer",
        "cross",
        "group",
        "order",
        "by",
        "having",
        "limit",
        "offset",
        "union",
        "all",
        "distinct",
        "case",
        "when",
        "default",
        "primary",
        "key",
        "foreign",
        "references",
        "unique",
        "constraint",
        "cascade",
        "restrict",
        "replace",
        "public",
        "authenticated",
        "anon",
        "service_role",
        "permissive",
        "restrictive",
        "usage",
        "privileges",
        "commit",
        "rollback",
        "transaction",
    ];

    const TYPES: &[&str] = &[
        "int",
        "integer",
        "bigint",
        "smallint",
        "serial",
        "bigserial",
        "numeric",
        "decimal",
        "real",
        "text",
        "varchar",
        "char",
        "boolean",
        "bool",
        "uuid",
        "date",
        "time",
        "timestamp",
        "timestamptz",
        "interval",
        "json",
        "jsonb",
        "bytea",
        "void",
        "trigger",
        "record",
        "setof",
    ];

    fn is_ident_start(b: u8) -> bool {
        b.is_ascii_alphabetic() || b == b'_'
    }

    fn is_ident(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }

    /// The end of a `$tag$` opener starting at `i`, if one starts there (`$1` is a parameter, not
    /// a dollar quote).
    fn dollar_open(b: &[u8], i: usize) -> Option<usize> {
        let mut j = i + 1;
        if j < b.len() && is_ident_start(b[j]) {
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
        }
        (j < b.len() && b[j] == b'$').then_some(j + 1)
    }

    pub(super) fn spans(
        source: &str,
        mut meter: Meter,
        budget: Duration,
    ) -> Result<Spans, Abandon> {
        let b = source.as_bytes();
        let mut out: Spans = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if meter.past(budget) {
                return Err(Abandon::OverBudget);
            }
            let c = b[i];
            let start = i;
            if c == b'-' && b.get(i + 1) == Some(&b'-') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                out.push((TokenClass::Comment, start..i));
            } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
                i += 2;
                while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                    i += 1;
                }
                i = (i + 2).min(b.len());
                out.push((TokenClass::Comment, start..i));
            } else if c == b'\'' {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\'' {
                        if b.get(i + 1) == Some(&b'\'') {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                out.push((TokenClass::String, start..i));
            } else if let Some(open_end) = (c == b'$').then(|| dollar_open(b, i)).flatten() {
                let tag = &b[i..open_end];
                i = open_end;
                while i < b.len() && !b[i..].starts_with(tag) {
                    i += 1;
                }
                i = (i + tag.len()).min(b.len());
                out.push((TokenClass::String, start..i));
            } else if c == b'"' {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
                i = (i + 1).min(b.len());
                out.push((TokenClass::Variable, start..i));
            } else if c.is_ascii_digit() {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                    i += 1;
                }
                out.push((TokenClass::Number, start..i));
            } else if is_ident_start(c) {
                while i < b.len() && is_ident(b[i]) {
                    i += 1;
                }
                let word = source[start..i].to_ascii_lowercase();
                if KEYWORDS.contains(&word.as_str()) {
                    out.push((TokenClass::Keyword, start..i));
                } else if TYPES.contains(&word.as_str()) {
                    out.push((TokenClass::Type, start..i));
                } else if b.get(i) == Some(&b'(') {
                    out.push((TokenClass::Function, start..i));
                }
            } else if matches!(
                c,
                b'=' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'|' | b'&' | b'!' | b'~'
            ) || (c == b':' && b.get(i + 1) == Some(&b':'))
            {
                i += if c == b':' { 2 } else { 1 };
                out.push((TokenClass::Operator, start..i));
            } else if matches!(c, b'(' | b')' | b',' | b';' | b'.' | b'[' | b']') {
                i += 1;
                out.push((TokenClass::Punctuation, start..i));
            } else {
                i += 1;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(h: &Highlighted, class: TokenClass) -> bool {
        h.lines.iter().flatten().any(|(c, _)| *c == class)
    }

    fn text_of<'a>(source: &'a str, h: &Highlighted, class: TokenClass) -> Vec<&'a str> {
        let ranges = line_ranges(source);
        let mut out = Vec::new();
        for (n, spans) in h.lines.iter().enumerate() {
            for (c, r) in spans {
                if *c == class {
                    out.push(&source[ranges[n].start + r.start..ranges[n].start + r.end]);
                }
            }
        }
        out
    }

    /// One fixture per language: at least one keyword, string and comment span.
    fn fixture(path: &str) -> &'static str {
        match path {
            "a.rs" => "// note\nfn main() {\n    let s = \"hi\";\n    let n = 42;\n}\n",
            "a.ts" => "// note\nfunction f(x: number): string {\n  const s = \"hi\";\n  return s;\n}\n",
            "a.tsx" => "// note\nexport function C() {\n  const s = \"hi\";\n  return <div className=\"a\">{s}</div>;\n}\n",
            "a.js" => "// note\nfunction f() {\n  const s = 'hi';\n  return s;\n}\n",
            "a.py" => "# note\ndef f():\n    s = \"hi\"\n    return s\n",
            "a.sql" => "-- note\ncreate policy p on t for select using (owner = 'me');\n",
            other => panic!("no fixture for {other}"),
        }
    }

    #[test]
    fn every_language_yields_keyword_string_and_comment_spans() {
        for path in ["a.rs", "a.ts", "a.tsx", "a.js", "a.py", "a.sql"] {
            let src = fixture(path);
            let h = highlight(highlight_lang_for_path(path), src);
            assert_eq!(h.status, HighlightStatus::Highlighted, "{path}");
            assert_eq!(h.lines.len(), src.lines().count(), "{path}");
            for class in [TokenClass::Keyword, TokenClass::String, TokenClass::Comment] {
                assert!(has(&h, class), "{path} has no {class:?} span: {h:?}");
            }
        }
    }

    #[test]
    fn spans_cover_the_right_text() {
        let src = fixture("a.rs");
        let h = highlight(highlight_lang_for_path("a.rs"), src);
        assert!(text_of(src, &h, TokenClass::Keyword).contains(&"fn"));
        assert!(text_of(src, &h, TokenClass::String).contains(&"\"hi\""));
        assert!(text_of(src, &h, TokenClass::Comment)
            .iter()
            .any(|t| t.starts_with("// note")));
        assert!(text_of(src, &h, TokenClass::Number).contains(&"42"));
    }

    #[test]
    fn sql_spans_cover_the_right_text() {
        let src = fixture("a.sql");
        let h = highlight(highlight_lang_for_path("a.sql"), src);
        let keywords = text_of(src, &h, TokenClass::Keyword);
        for k in ["create", "policy", "select", "using"] {
            assert!(keywords.contains(&k), "{k} in {keywords:?}");
        }
        assert_eq!(text_of(src, &h, TokenClass::String), vec!["'me'"]);
        assert_eq!(text_of(src, &h, TokenClass::Comment), vec!["-- note"]);
    }

    #[test]
    fn a_multiline_construct_is_cut_at_line_boundaries() {
        let src = "/* one\n two */ select 1;\n$$ body\nmore $$;\n";
        let h = highlight(Some(HighlightLang::Sql), src);
        assert_eq!(h.lines.len(), 4);
        assert!(h.lines[0].iter().any(|(c, _)| *c == TokenClass::Comment));
        assert!(h.lines[1].iter().any(|(c, _)| *c == TokenClass::Comment));
        assert!(h.lines[2].iter().any(|(c, _)| *c == TokenClass::String));
        assert!(h.lines[3].iter().any(|(c, _)| *c == TokenClass::String));
        // Every range stays inside its own line.
        let ranges = line_ranges(src);
        for (n, spans) in h.lines.iter().enumerate() {
            for (_, r) in spans {
                assert!(r.end <= ranges[n].len(), "{n}: {r:?}");
            }
        }
    }

    #[test]
    fn dollar_params_and_escaped_quotes_do_not_open_strings() {
        let src = "select $1, 'it''s' from t;\n";
        let h = highlight(Some(HighlightLang::Sql), src);
        assert_eq!(text_of(src, &h, TokenClass::String), vec!["'it''s'"]);
    }

    #[test]
    fn malformed_input_degrades_to_plain_or_partial_without_panicking() {
        let junk = [
            "fn (((( \"unterminated\n  /* never closed\n }}}}",
            "\u{0}\u{1}\u{7f} garbage \u{1F600} \"",
            "<<<<<<< HEAD\nfn a(){}\n=======\nfn b(){}\n>>>>>>> x\n",
            "",
            "\n\n\n",
            "no trailing newline",
            "windows\r\nline\r\nendings\r\n",
        ];
        for path in ["a.rs", "a.ts", "a.tsx", "a.js", "a.py", "a.sql", "a.txt"] {
            for src in junk {
                let h = highlight(highlight_lang_for_path(path), src);
                assert_eq!(h.lines.len(), src.lines().count(), "{path} {src:?}");
                let ranges = line_ranges(src);
                for (n, spans) in h.lines.iter().enumerate() {
                    for (_, r) in spans {
                        assert!(r.start < r.end && r.end <= ranges[n].len());
                        assert!(src[ranges[n].clone()].get(r.clone()).is_some());
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_languages_are_plain() {
        let h = highlight(highlight_lang_for_path("Makefile"), "all:\n\techo hi\n");
        assert_eq!(h.status, HighlightStatus::Plain);
        assert_eq!(h.lines, vec![Vec::new(), Vec::new()]);
    }

    #[test]
    fn a_zero_budget_is_skipped_not_slow() {
        for path in ["a.rs", "a.sql"] {
            let h =
                highlight_with_budget(highlight_lang_for_path(path), fixture(path), Duration::ZERO);
            assert_eq!(h.status, HighlightStatus::Skipped, "{path}");
            assert!(h.lines.iter().all(Vec::is_empty));
        }
    }

    #[test]
    fn line_ranges_match_str_lines() {
        for src in ["", "a", "a\n", "a\nb", "a\r\nb\r\n", "\n\n", "a\n\nb\n"] {
            let from_ranges: Vec<&str> = line_ranges(src).iter().map(|r| &src[r.clone()]).collect();
            let expected: Vec<&str> = src.lines().collect();
            assert_eq!(from_ranges, expected, "{src:?}");
        }
    }

    #[test]
    fn class_names_line_up_with_indices() {
        for (i, class) in TokenClass::ALL.iter().enumerate() {
            assert_eq!(class.index(), i);
            assert_eq!(TokenClass::CLASS_NAMES[i], class.label());
        }
    }

    #[test]
    fn constant_builtin_index_matches_its_name() {
        assert_eq!(RECOGNIZED[CONSTANT_BUILTIN].0, "constant.builtin");
    }

    fn nested(open: &str, close: &str, n: usize) -> String {
        format!("{}{}\n", open.repeat(n), close.repeat(n))
    }

    /// The tree-sitter highlights started on this thread so far.
    fn parses_started() -> usize {
        PARSES_STARTED.with(std::cell::Cell::get)
    }

    // "Skipped quickly" is a work count (#994): the structural guard skips the file before any
    // parse, and the parse is the super-linear cost. A wall-time bound measured the machine's
    // load as much as the guard. The guards themselves are one linear pass over the source.

    #[test]
    fn pathologically_deep_input_is_skipped_before_any_parse() {
        for (path, open, close) in [("a.js", "[", "]"), ("a.rs", "(", ")"), ("a.py", "[", "]")] {
            let src = nested(open, close, 100_000);
            let before = parses_started();
            let h = highlight(highlight_lang_for_path(path), &src);
            assert_eq!(h.status, HighlightStatus::Skipped, "{path}");
            assert!(h.lines.iter().all(Vec::is_empty));
            assert_eq!(parses_started(), before, "{path} was parsed");
        }
    }

    #[test]
    fn a_multi_megabyte_minified_line_is_skipped_before_any_parse() {
        let line = format!("var a=[{}];", "1,".repeat(2_000_000));
        assert!(line.len() > 4_000_000);
        let before = parses_started();
        let h = highlight(highlight_lang_for_path("a.min.js"), &line);
        assert_eq!(h.status, HighlightStatus::Skipped);
        assert_eq!(h.lines.len(), 1);
        assert_eq!(parses_started(), before, "the line was parsed");
    }

    /// A loose watchdog over the cancelled parse below: it only stops a test that would
    /// otherwise run on, never a speed bound (#994). What the test proves is said by the flag.
    const HANG: Duration = Duration::from_secs(60);

    #[test]
    fn the_watchdog_cancels_a_parse_the_guards_did_not_catch() {
        // Straight into the tree-sitter path, past the structural guard: only the cancellation
        // flag can stop tree-sitter inside its parse. Without the flag the result is still
        // `OverBudget`, from the event loop's own clock check once the parse is done, and on
        // this input that came in under a second in a debug build (#994: the mutant that passes
        // no flag finished this test in 0.90 s), so neither the result nor a wall time tells a
        // working flag from a broken one. The proof is that tree-sitter stopped on the flag.
        let src = nested("[", "]", 200_000);
        let stopped_before = STOPPED_BY_THE_FLAG.with(std::cell::Cell::get);
        let t = Instant::now();
        let r = tree_sitter_spans(
            SourceLang::JavaScript,
            &src,
            Duration::from_millis(100),
            HighlightClock::Wall,
        );
        assert!(matches!(r, Err(Abandon::OverBudget)));
        assert_eq!(
            STOPPED_BY_THE_FLAG.with(std::cell::Cell::get),
            stopped_before + 1,
            "the parse was not stopped by the cancellation flag"
        );
        assert!(t.elapsed() < HANG, "{:?}", t.elapsed());
    }

    #[test]
    fn ordinary_code_just_under_the_guards_still_highlights() {
        let src = format!("var a = {};\n", nested("[", "]", 900).trim());
        let before = parses_started();
        // The subject is the guards, not the budget: read within a budget no loaded runner
        // reaches (#994), as the 900 nested brackets are the heaviest highlight in this file.
        let h = highlight_with_budget(
            highlight_lang_for_path("a.js"),
            &src,
            Duration::from_secs(600),
        );
        assert_eq!(h.status, HighlightStatus::Highlighted);
        // The count the two skip tests above rely on counts a real parse.
        assert_eq!(parses_started(), before + 1);
    }
}
