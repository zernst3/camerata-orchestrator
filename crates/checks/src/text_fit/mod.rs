//! Does a linter's row agree with the text of the rule it stands for?
//!
//! ESLint, Ruff and the gateway's regex floor report every place of one shape. The rule texts
//! call some of those places correct (`== null`, a skip with a reason, a statement joined from
//! constants) and some "not determined". This module reads the file at the reported line and
//! answers one of three things ([`Fit`]): the row is a fault, the row can't be decided here and
//! goes to a reviewer, or the text calls the code correct. What a "correct" does to the row is the
//! caller's choice: a row about security is held and never dropped, any other makes no row and is
//! counted.
//!
//! Everything here is pure and works on one file's text. It fails towards the row: a file that
//! does not parse, a rule with no reader and a line with nothing to judge all keep the row.

mod calls;
mod ecma;
mod exec_receiver;
mod files;
mod log;
mod python;
mod secret_names;
mod sql;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use tree_sitter::{Node, Tree};

pub use exec_receiver::ExecReceiver;

use crate::client_server::syntax::module::Module;
use crate::extract::{lang_for_path, SourceLang};

/// How a reported place stands to the rule's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The text calls it correct. The words end the sentence "the rule text calls this correct
    /// because ...": a held security row says them, and the count of places left out names them.
    Correct(&'static str),
    /// The text calls it "not determined", or only a reader can tell. The note says what is open.
    Unclear(&'static str),
    /// A fault that the text itself calls low at most. The note says why.
    Low(&'static str),
    /// The text calls it a fault, or nothing here speaks against the row.
    Fault,
}

impl Fit {
    fn rank(self) -> u8 {
        match self {
            Fit::Correct(_) => 0,
            Fit::Unclear(_) => 1,
            Fit::Low(_) => 2,
            Fit::Fault => 3,
        }
    }

    /// The answer for a line that holds several places: the one that weighs most.
    fn or_worse(self, other: Fit) -> Fit {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }

    /// The heaviest of `fits`, or `None` when there is nothing to judge.
    fn heaviest(fits: impl IntoIterator<Item = Fit>) -> Option<Fit> {
        fits.into_iter().reduce(Fit::or_worse)
    }
}

/// A longer file is data or a bundle: its rows stay as the tool reported them.
const MAX_PARSED_BYTES: usize = 1_000_000;

/// One file, parsed once and asked about many rows.
pub struct FileText<'s> {
    path: &'s str,
    source: &'s str,
    lang: Option<SourceLang>,
    tree: Option<Tree>,
    /// What the file declares, read when a row first asks for it.
    module: OnceLock<Option<Module<'s>>>,
    /// The answers for the lines that a row about a shell command named: a bundle is one line
    /// with hundreds of rows, and each answer reads every call of the line.
    commands: Mutex<HashMap<usize, CommandLine>>,
}

/// What [`FileText::exec_receiver`] and [`FileText::command_call`] say about one line.
#[derive(Clone, Copy)]
struct CommandLine {
    receiver: Option<ExecReceiver>,
    call: Option<usize>,
}

impl<'s> FileText<'s> {
    pub fn new(path: &'s str, source: &'s str) -> Self {
        let lang = lang_for_path(path);
        let tree = lang
            .filter(|_| source.len() <= MAX_PARSED_BYTES)
            .and_then(|lang| parse(lang, source));
        FileText {
            path,
            source,
            lang,
            tree,
            module: OnceLock::new(),
            commands: Mutex::default(),
        }
    }

    /// The fit of one linter row: `lint` is the tool's own id (`prefer-const`, `S608`), `line`
    /// is 1-based, `message` is the tool's text.
    pub fn lint_row(&self, lint: &str, line: usize, message: &str) -> Fit {
        if matches!(lint, "S105" | "S106" | "S107") {
            return secret_names::fit(self, line);
        }
        if lint == "S608" {
            return self.sql_row(line);
        }
        match (self.lang, &self.tree) {
            (Some(SourceLang::Python), Some(tree)) => {
                python::fit(self, tree.root_node(), lint, line)
            }
            (
                Some(SourceLang::JavaScript | SourceLang::TypeScript | SourceLang::Tsx),
                Some(tree),
            ) => ecma::fit(self, tree.root_node(), lint, line, message),
            _ => Fit::Fault,
        }
    }

    /// The fit of a "SQL text built from values" row at `line`, whichever check made it.
    pub fn sql_row(&self, line: usize) -> Fit {
        match (self.lang, &self.tree) {
            (Some(SourceLang::Rust) | None, _) | (_, None) => Fit::Fault,
            (Some(lang), Some(tree)) => sql::fit(self, lang, tree.root_node(), line),
        }
    }

    /// The fit of a row of the bundled Semgrep rules; `id` is the rule's normalized id.
    pub fn semgrep_row(&self, id: &str, line: usize) -> Fit {
        let check = id.strip_prefix("camerata.security.").unwrap_or(id);
        // A taint row has followed the value from a request to the place, so only a piece shown
        // to be safe speaks against it.
        let traced = check.starts_with("taint-");
        let fit = if check.starts_with("hardcoded-secret") {
            secret_names::fit(self, line)
        } else if check.contains("sql-") {
            self.sql_row(line)
        } else if check.contains("exec-injection")
            || check.contains("command-injection")
            || check == "subprocess-shell-true"
        {
            self.call_row(|scope, line| calls::command(scope, line, traced), line)
        } else if check.starts_with("weak-hash") {
            self.call_row(calls::weak_hash, line)
        } else if check.starts_with("path-traversal") {
            self.call_row(calls::file_path, line)
        } else if check.starts_with("taint-log-") {
            return self.call_row(log::log_line, line);
        } else if check == "yaml-unsafe-load" {
            self.call_row(calls::deserialize, line)
        } else {
            Fit::Fault
        };
        match fit {
            Fit::Unclear(_) if traced => Fit::Fault,
            other => other,
        }
    }

    /// What the `exec` or `execSync` of a row about a shell command in JavaScript runs on, when it
    /// is known to start no program. `None` for every other row, and when the file does not show it.
    pub fn exec_receiver(&self, id: &str, line: usize) -> Option<ExecReceiver> {
        self.command_line(id, line)?.receiver
    }

    /// Where the call starts that a row about a shell command in JavaScript names. The command and
    /// its arguments are one fault, also where they stand on several lines and each got a row.
    pub fn command_call(&self, id: &str, line: usize) -> Option<usize> {
        self.command_line(id, line)?.call
    }

    fn command_line(&self, id: &str, line: usize) -> Option<CommandLine> {
        let module = self.module_for_commands(id)?;
        let mut read = self.commands.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = read.entry(line).or_insert_with(|| CommandLine {
            receiver: exec_receiver::at_line(module, line),
            call: exec_receiver::command_around(module, line),
        });
        Some(*answer)
    }

    fn module_for_commands(&self, id: &str) -> Option<&Module<'s>> {
        if id != "camerata.security.taint-command-injection-js" {
            return None;
        }
        self.tree.as_ref()?;
        self.module
            .get_or_init(|| Module::read(self.path, self.source))
            .as_ref()
    }

    /// The fit of a row of the gateway's text search; `rule_id` is the corpus rule it stands
    /// for and `line` is 0 for a row about the file itself.
    pub fn floor_row(&self, rule_id: &str, line: usize) -> Fit {
        match rule_id {
            "SEC-NO-RAW-SQL-CONCAT-1" => self.sql_row(line),
            "SEC-NO-HARDCODED-SECRETS-1" => secret_names::floor_fit(self, line),
            "SEC-NO-UNSAFE-DESERIALIZATION-1" => self.call_row(calls::deserialize, line),
            "SEC-NO-DISABLED-TLS-1" => match files::tls_setting(self) {
                Some(fit) => fit,
                None => self.call_row(calls::tls_off, line),
            },
            "SEC-NO-PRIVATE-KEY-1" => files::private_key(self),
            "SEC-NO-VENDOR-TOKEN-1" => files::vendor_token(self, line),
            "SEC-NO-SECRET-FILE-1" => files::secret_file(self),
            "ARCH-NO-SECRETS-IN-URL-1" => files::secret_in_url(self, line),
            _ => Fit::Fault,
        }
    }

    fn call_row(&self, judge: impl Fn(&sql::Scope, usize) -> Fit, line: usize) -> Fit {
        match (self.lang, &self.tree) {
            (Some(SourceLang::Rust) | None, _) | (_, None) => Fit::Fault,
            (Some(lang), Some(tree)) => judge(&sql::Scope::new(self, lang, tree.root_node()), line),
        }
    }

    /// Generated, bundled, minified or copied code, which nobody writes by hand.
    pub fn is_not_hand_written(&self) -> bool {
        use crate::extract::clone::skip;
        skip::is_vendored_path(self.path)
            || crate::dead_code_checker::exclusions::is_generated_path(self.path)
            || self.path.contains(".min.")
            || self.path.contains(".bundle.")
            || crate::dead_code_checker::exclusions::has_generated_marker(self.source)
    }

    pub fn is_test(&self) -> bool {
        crate::extract::paths::is_test_path(self.path)
    }

    fn text(&self, node: Node) -> &'s str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    /// The text of 1-based `line`.
    fn line_text(&self, line: usize) -> &'s str {
        self.source
            .lines()
            .nth(line.saturating_sub(1))
            .unwrap_or("")
    }
}

fn parse(lang: SourceLang, source: &str) -> Option<Tree> {
    use crate::extract::{ecma, python};
    match lang {
        SourceLang::TypeScript => ecma::parse(ecma::EcmaDialect::TypeScript, source),
        SourceLang::Tsx => ecma::parse(ecma::EcmaDialect::Tsx, source),
        SourceLang::JavaScript => ecma::parse(ecma::EcmaDialect::JavaScript, source),
        SourceLang::Python => python::parse(source),
        SourceLang::Rust => None,
    }
}

fn first_line(node: Node) -> usize {
    node.start_position().row + 1
}

fn last_line(node: Node) -> usize {
    node.end_position().row + 1
}

fn named_children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// Every node of the tree for which `keep` answers true, in source order.
fn collect<'t>(root: Node<'t>, keep: &dyn Fn(Node<'t>) -> bool) -> Vec<Node<'t>> {
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if keep(node) {
            found.push(node);
        }
        let mut children = named_children(node);
        children.reverse();
        stack.extend(children);
    }
    found
}

/// `node`'s parents, nearest first.
fn ancestors(node: Node) -> impl Iterator<Item = Node> {
    std::iter::successors(node.parent(), |n| n.parent())
}

/// The words of a comment beside `node`: at the end of its first or last line, or on the lines
/// directly above the statement it stands in. Linter directives do not count as words, a text
/// after ` -- ` in one does.
fn comment_beside(file: &FileText, root: Node, node: Node) -> Option<String> {
    let mut statement = node;
    for up in ancestors(node) {
        if matches!(
            up.kind(),
            "program"
                | "module"
                | "statement_block"
                | "block"
                | "class_body"
                | "object"
                | "arguments"
        ) {
            break;
        }
        statement = up;
    }
    let (from, to) = (first_line(node), last_line(node));
    let above = first_line(statement);
    let comments = collect(root, &|n| n.kind() == "comment");
    let mut wanted_above = above;
    let mut words: Vec<String> = Vec::new();
    for comment in comments.iter().rev() {
        let (start, end) = (first_line(*comment), last_line(*comment));
        let own_line = file
            .line_text(start)
            .trim_start()
            .starts_with(['/', '#', '*', '{']);
        let beside = start == from || start == to || start == first_line(statement);
        let over = own_line && (end + 1 == wanted_above || end + 1 == from);
        if !(beside || over) {
            continue;
        }
        if over && end + 1 == wanted_above {
            wanted_above = start;
        }
        if let Some(said) = comment_words(file.text(*comment)) {
            words.push(said);
        }
    }
    (!words.is_empty()).then(|| words.join(" "))
}

/// The lower-case words of a text: runs of letters and digits.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn has_word(text: &str, wanted: &[&str]) -> bool {
    words(text).iter().any(|w| wanted.contains(&w.as_str()))
}

/// The part of a dotted name after its last dot.
fn last_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name).trim()
}

/// What a comment says once its marks are gone, or `None` for a bare linter directive.
fn comment_words(raw: &str) -> Option<String> {
    let body = raw
        .trim_start_matches(['/', '*', '#', '!', ' '])
        .trim_end_matches(['/', '*', ' '])
        .trim();
    const DIRECTIVES: &[&str] = &[
        "eslint",
        "biome-ignore",
        "@ts-",
        "ts-",
        "noqa",
        "type:",
        "pylint",
        "prettier-",
        "tslint",
        "ruff",
        "pragma",
        "nosec",
        "istanbul",
        "c8 ",
        "v8 ",
    ];
    let said = if DIRECTIVES.iter().any(|d| body.starts_with(d)) {
        // `eslint-disable-next-line x -- the reason`, `biome-ignore lint/x: the reason`.
        body.split_once(" -- ")
            .or_else(|| {
                body.starts_with("biome-ignore")
                    .then(|| body.split_once(": "))?
            })
            .map_or("", |(_, reason)| reason)
    } else {
        body
    };
    let said = said.trim();
    said.chars()
        .any(char::is_alphabetic)
        .then(|| said.to_string())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_calls;
#[cfg(test)]
mod tests_complete;
#[cfg(test)]
mod tests_exec_doubt;
#[cfg(test)]
mod tests_exec_forms;
#[cfg(test)]
mod tests_exec_receiver;
#[cfg(test)]
mod tests_files;
#[cfg(test)]
mod tests_hostile;
#[cfg(test)]
mod tests_no_guess;
#[cfg(test)]
mod tests_origin;
#[cfg(test)]
mod tests_places_js;
#[cfg(test)]
mod tests_places_py;
#[cfg(test)]
mod tests_secret_values;
#[cfg(test)]
mod tests_sql;
