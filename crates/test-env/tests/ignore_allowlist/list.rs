//! Reads the allowlist. Two kinds of line, plus blank lines and `#` comments:
//!
//! ```text
//! crates/x/tests/big.rs::a_harness_test  # perf: what it measures
//! crates/x/tests/big.rs::a_slow_test  # wall time (gate step big-run): why it is slow
//! gate step big-run: cargo test -p x --locked --test big -- --ignored --exact a_slow_test
//! ```
//!
//! A row names one ignored test (`path::fn_name`) and its reason: one of [`PERMITTED`], or
//! `wall time` for a correctness test that is ignored only because it is slow. Any reason may
//! end with `(gate step <name>)` when a gate runs the test as the named step; `wall time`
//! requires it. A `gate step` line is one command of that step; a step may have several. A gate
//! runs only the steps written into it. The text after the reason says what the harness needs
//! and never names a vendor or a client (see [`named_words`]).

/// The permitted reasons other than wall time.
pub const PERMITTED: [&str; 7] = [
    "perf",
    "live network",
    "keychain",
    "real tokens",
    "outside data",
    "baseline re-approval",
    "external tool",
];

/// The sentence every refusal of a reason ends with.
pub const PERMITTED_SENTENCE: &str = "The permitted reasons are perf, live network, keychain, \
     real tokens, outside data, baseline re-approval, external tool and wall time; any permitted \
     reason may end with `(gate step <name>)`, and wall time requires it.";

/// Vendor names a reason never carries, matched whole and in any case. Most names are caught
/// by [`named_words`]'s capital letter rule; these are the ones commonly written in lower case.
const VENDORS: [&str; 16] = [
    "anthropic",
    "openai",
    "openrouter",
    "google",
    "gemini",
    "microsoft",
    "azure",
    "aws",
    "amazon",
    "apple",
    "github",
    "supabase",
    "firebase",
    "vercel",
    "netlify",
    "cloudflare",
];

/// Upper-case words a reason may carry: common acronyms, not names.
const ACRONYMS: [&str; 20] = [
    "AI", "API", "CI", "CLI", "CPU", "CSV", "GB", "HTTP", "HTTPS", "ID", "JSON", "KB", "LLM", "MB",
    "OS", "PDF", "TLS", "URL", "UTF", "XLSX",
];

pub enum Reason {
    /// One of [`PERMITTED`], optionally run by the named gate step.
    Plain { step: Option<String> },
    /// Wall time, run by the named gate step.
    WallTime { step: String },
}

pub struct Row {
    pub line: usize,
    pub file: String,
    pub name: String,
    pub reason: Reason,
}

pub struct Step {
    pub line: usize,
    pub name: String,
    pub command: String,
}

pub struct Allowlist {
    pub rows: Vec<Row>,
    pub steps: Vec<Step>,
    /// One sentence per line that is refused on its own (its shape, reason or wording).
    pub refusals: Vec<String>,
}

/// The list's comment marker: a line that starts with it is a comment, and on a row it starts
/// the note that carries the reason. It is named here because the workspace keeps a check
/// (`unit_keys_are_split_on_hash_only_in_the_github_adapter`) that refuses a literal `#`
/// split outside the work item adapter, where `#` is part of a unit key; here it is not.
const COMMENT: char = '#';

/// Parses the list. `label` names it in refusals.
pub fn parse(text: &str, label: &str) -> Allowlist {
    let mut list = Allowlist {
        rows: Vec::new(),
        steps: Vec::new(),
        refusals: Vec::new(),
    };
    for (n, raw) in text.lines().enumerate() {
        let line = n + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with(COMMENT) {
            continue;
        }
        if let Some(step) = trimmed.strip_prefix("gate step ") {
            match step.split_once(':') {
                Some((name, command)) if is_step_name(name.trim()) && !command.trim().is_empty() => {
                    let command = command.trim();
                    if !command.starts_with("cargo test ")
                        || command.contains(['|', '&', ';', '<', '>', '`', '\n'])
                        || command.contains("$(")
                    {
                        list.refusals.push(format!(
                            "{label} line {line}: the gate step {} must be one cargo test command \
                             with no shell operator (|, &, ;, <, > or a substitution), so that a \
                             failing test fails the step: {command}",
                            name.trim()
                        ));
                        continue;
                    }
                    if let Some(bad) = command.chars().find(|c| !is_plain_step_char(*c)) {
                        list.refusals.push(format!(
                            "{label} line {line}: the gate step {} must be a plain word list. The \
                             gate runs it as words with no shell, so a variable, wildcard, quote \
                             or escape would not mean what it says; it holds `{bad}`. Use only \
                             letters, digits, spaces and - _ : . / =: {command}",
                            name.trim()
                        ));
                        continue;
                    }
                    if command.split_whitespace().any(|w| {
                        ["--no-run", "--list", "--skip"]
                            .iter()
                            .any(|f| w == *f || w.starts_with(&format!("{f}=")))
                    }) {
                        list.refusals.push(format!(
                            "{label} line {line}: the gate step {} runs no test with --no-run, \
                             --list or --skip in its command; drop the flag: {command}",
                            name.trim()
                        ));
                        continue;
                    }
                    list.steps.push(Step {
                        line,
                        name: name.trim().to_string(),
                        command: command.trim().to_string(),
                    })
                }
                _ => list.refusals.push(format!(
                    "{label} line {line}: a gate step line reads `gate step <name>: <command>`, \
                     with a name of lower-case letters, digits and dashes; this one does not: {trimmed}"
                )),
            }
            continue;
        }
        let (entry, note) = match trimmed.split_once(COMMENT) {
            Some((entry, note)) => (entry.trim(), Some(note.trim())),
            None => (trimmed, None),
        };
        let Some((file, name)) = entry
            .rsplit_once("::")
            .filter(|(f, n)| !f.is_empty() && !f.contains(char::is_whitespace) && is_ident(n))
        else {
            list.refusals.push(format!(
                "{label} line {line}: not a row (`path::test_name  # reason: what it needs`) or a \
                 gate step (`gate step <name>: <command>`): {trimmed}"
            ));
            continue;
        };
        let at = format!("{label} line {line}: the row for the test {name} in {file}");
        let Some(note) = note.filter(|n| !n.is_empty()) else {
            list.refusals
                .push(format!("{at} gives no reason. {PERMITTED_SENTENCE}"));
            continue;
        };
        let (given, text) = note.split_once(':').unwrap_or((note, ""));
        let given = given.trim();
        let text = text.trim();
        let (base, step) = match given.split_once(" (gate step ") {
            Some((base, rest)) => match rest.strip_suffix(')') {
                Some(step) if is_step_name(step) => (base.trim(), Some(step)),
                _ => {
                    list.refusals.push(format!(
                        "{at} names a malformed gate step in \"{given}\"; write `(gate step \
                         <name>)` with a name of lower-case letters, digits and dashes."
                    ));
                    continue;
                }
            },
            None => (given, None),
        };
        let reason = if base == "wall time" {
            let Some(step) = step else {
                list.refusals.push(format!(
                    "{at} gives wall time but names no gate step; write `wall time (gate step \
                     <name>)` and define the step with a `gate step <name>:` line that runs the \
                     test."
                ));
                continue;
            };
            Reason::WallTime {
                step: step.to_string(),
            }
        } else if PERMITTED.contains(&base) {
            Reason::Plain {
                step: step.map(str::to_string),
            }
        } else {
            list.refusals.push(format!(
                "{at} gives the reason \"{given}\", which is not a permitted reason. A test that \
                 exposes a bug is never ignored. {PERMITTED_SENTENCE}"
            ));
            continue;
        };
        if text.is_empty() {
            list.refusals.push(format!(
                "{at} says nothing after its reason; say what the harness needs or measures."
            ));
            continue;
        }
        for word in named_words(text) {
            list.refusals.push(format!(
                "{at} names \"{word}\" in its reason. A reason says what kind of harness the test \
                 is, never a vendor or client name; reword it (an acronym such as PDF or an \
                 environment variable such as CAMERATA_FIXTURES_DIR is fine)."
            ));
        }
        list.rows.push(Row {
            line,
            file: file.to_string(),
            name: name.to_string(),
            reason,
        });
    }
    list
}

/// The words of a reason that read as a vendor or client name: a known vendor in any case, or
/// any word with a capital letter that is not a listed acronym, an environment variable name
/// (capitals with an underscore) or a number with a unit (`200K`). A client name written as the
/// proper noun it is gets caught without this file ever naming a client; one written all in
/// lower case does not, so a reviewer still reads every new row.
pub fn named_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .filter(|w| {
            let lower = w.to_lowercase();
            if VENDORS.contains(&lower.as_str()) {
                return true;
            }
            if !w.chars().any(char::is_uppercase) || w.starts_with(|c: char| c.is_ascii_digit()) {
                return false;
            }
            let all_caps = w
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            let env_var =
                all_caps && w.contains('_') && w.starts_with(|c: char| c.is_ascii_uppercase());
            !(env_var || ACRONYMS.contains(w))
        })
        .map(str::to_string)
        .collect()
}

/// The mark before an issue number (`#631`) in an ignore reason.
const ISSUE_MARK: char = '#';

/// A character a gate step command may hold. The gate splits the command on spaces and runs
/// the words with no shell, so anything a shell would expand or strip (`$`, `*`, `?`, `[`,
/// `{`, `~`, `!`, quotes, a backslash, `#`) is refused rather than passed on as a literal.
fn is_plain_step_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | ':' | '.' | '/' | '=')
}

/// The words of an ignore attribute's own reason that admit a known failure: bug, flaky,
/// broken, fail, failed, fails or failing, known red (also `known-red` and `known_red`), wrong, regression, FIXME, TODO (whole words in any
/// case, with their plurals) or an issue reference `#<digits>`. The first one is returned as
/// written. A test that exposes a bug is never ignored, so such a reason is refused whatever
/// its row says. A failure word inside another word (`debug`, `wrongful`) does not count.
pub fn known_failure(reason: &str) -> Option<String> {
    const WORDS: [&str; 15] = [
        "bug",
        "bugs",
        "flaky",
        "flakey",
        "broken",
        "fail",
        "failed",
        "fails",
        "failing",
        "wrong",
        "regression",
        "regressions",
        "fixme",
        "todo",
        "todos",
    ];
    // (start, end) byte ranges of the alphanumeric words, in order.
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (at, c) in reason.char_indices().chain([(reason.len(), ' ')]) {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(at),
            (false, Some(s)) => {
                words.push((s, at));
                start = None;
            }
            _ => {}
        }
    }
    for (k, &(s, e)) in words.iter().enumerate() {
        let word = reason[s..e].to_lowercase();
        if WORDS.contains(&word.as_str()) {
            return Some(reason[s..e].to_string());
        }
        if word == "known" {
            if let Some(&(s2, e2)) = words.get(k + 1) {
                if reason[s2..e2].eq_ignore_ascii_case("red")
                    && reason[e..s2]
                        .chars()
                        .all(|c| c.is_whitespace() || c == '-' || c == '_')
                {
                    return Some(reason[s..e2].to_string());
                }
            }
        }
        // `#631`: the word is all digits and a `#` comes right before it.
        if word.chars().all(|c| c.is_ascii_digit()) && reason[..s].ends_with(ISSUE_MARK) {
            return Some(reason[s - 1..e].to_string());
        }
    }
    None
}

fn is_ident(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_step_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
