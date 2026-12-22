//! Ruff rows against the texts of the Python rules.

use tree_sitter::Node;

use super::{
    ancestors, collect, first_line, last_line, last_part, named_children, words, FileText, Fit,
};

pub(super) fn fit(file: &FileText, root: Node, lint: &str, line: usize) -> Fit {
    match lint {
        "E722" | "BLE001" => broad_except(file, root, line),
        // PYTHON-TYPE-HINTS-1: a function without hints is never a fault.
        "ANN001" | "ANN201" => Fit::Correct("the text never calls a missing hint a fault"),
        _ => Fit::Fault,
    }
}

const GOES_ON: &str =
    "the error is written down and the code goes on; whether the caller learns that the step failed is \
     for a reader";

fn broad_except(file: &FileText, root: Node, line: usize) -> Fit {
    if file.is_test() || file.is_not_hand_written() {
        return Fit::Correct("the file is a test or generated");
    }
    let Some(clause) = collect(root, &|n| n.kind() == "except_clause")
        .into_iter()
        .find(|n| first_line(*n) <= line && line <= last_line(*n))
        .map(|outer| {
            // The innermost clause that starts on the line.
            collect(outer, &|n| {
                n.kind() == "except_clause" && first_line(n) == line
            })
            .into_iter()
            .last()
            .unwrap_or(outer)
        })
    else {
        return Fit::Fault;
    };
    let head = file.text(clause).split(':').next().unwrap_or("");
    let catches_all = head.trim() == "except" || head.contains("BaseException");
    let Some(body) = named_children(clause)
        .into_iter()
        .find(|n| n.kind() == "block")
    else {
        return Fit::Fault;
    };
    let raises = !collect(body, &|n| n.kind() == "raise_statement").is_empty();
    if catches_all {
        // It also catches Ctrl+C and the end of the process: only raising again helps.
        return if raises {
            Fit::Correct("the handler raises the error again")
        } else {
            Fit::Fault
        };
    }
    if raises {
        return Fit::Correct("the handler raises the error again");
    }
    let statements: Vec<Node> = named_children(body)
        .into_iter()
        .filter(|n| n.kind() != "comment")
        .collect();
    let explained = collect(clause, &|n| n.kind() == "comment")
        .into_iter()
        .chain(comment_above(clause, root))
        .any(|c| super::comment_words(file.text(c)).is_some());
    if statements.iter().all(|s| drops_silently(file, *s)) {
        let claims_success = statements
            .iter()
            .any(|s| file.text(*s).trim() == "return True");
        return match (explained, claims_success) {
            (true, false) => Fit::Correct("a comment explains why the error is dropped"),
            (true, true) => Fit::Unclear("the handler answers that the step worked"),
            (false, _) => Fit::Fault,
        };
    }
    let text = file.text(body);
    let ends_the_step = !collect(body, &|n| {
        matches!(n.kind(), "return_statement" | "continue_statement")
    })
    .is_empty()
        || text.contains("sys.exit(")
        || ancestors(clause).any(|n| matches!(n.kind(), "for_statement" | "while_statement"));
    if reports(file, body) {
        return if ends_the_step || explained {
            Fit::Correct("the handler reports the error and ends the step")
        } else {
            Fit::Unclear(GOES_ON)
        };
    }
    if returns_a_failure(file, clause, body) {
        return Fit::Correct("the handler returns a failure");
    }
    Fit::Unclear("the handler neither writes the error down nor drops it; what the caller learns is for a reader")
}

fn comment_above<'t>(clause: Node, root: Node<'t>) -> Option<Node<'t>> {
    let line = first_line(clause);
    collect(root, &|n| n.kind() == "comment" && last_line(n) + 1 == line)
        .into_iter()
        .next()
}

/// `pass`, `...`, `continue`, `break` or the return of an empty value.
fn drops_silently(file: &FileText, statement: Node) -> bool {
    match statement.kind() {
        "pass_statement" | "continue_statement" | "break_statement" => true,
        "return_statement" => {
            let value = file.text(statement).trim_start_matches("return").trim();
            matches!(
                value,
                "" | "None"
                    | "[]"
                    | "{}"
                    | "()"
                    | "\"\""
                    | "''"
                    | "0"
                    | "False"
                    | "True"
                    | "set()"
                    | "dict()"
                    | "list()"
            )
        }
        "expression_statement" => file.text(statement).trim() == "...",
        _ => false,
    }
}

/// A log line, a `print` or a call to an error tracker.
fn reports(file: &FileText, body: Node) -> bool {
    const LEVELS: &[&str] = &[
        "debug",
        "info",
        "warn",
        "warning",
        "error",
        "critical",
        "exception",
        "log",
    ];
    const SENDERS: &[&str] = &[
        "print",
        "print_exc",
        "capture_exception",
        "capture_message",
        "record_exception",
        "notice_error",
        "report_exception",
    ];
    collect(body, &|n| n.kind() == "call")
        .into_iter()
        .any(|call| {
            let name = call
                .child_by_field_name("function")
                .map_or("", |f| file.text(f));
            let last = last_part(name);
            SENDERS.contains(&last)
                || name.ends_with("stderr.write")
                || (name.contains('.') && LEVELS.contains(&last))
        })
}

/// The value handed back says that it failed: it holds the caught error, or names a failure.
fn returns_a_failure(file: &FileText, clause: Node, body: Node) -> bool {
    let head = file.text(clause).split(':').next().unwrap_or("");
    let bound = head.split(" as ").nth(1).map(str::trim);
    collect(body, &|n| n.kind() == "return_statement")
        .into_iter()
        .any(|ret| {
            names_a_failure(file.text(ret))
                || bound.is_some_and(|name| {
                    !collect(ret, &|n| n.kind() == "identifier" && file.text(n) == name).is_empty()
                })
        })
}

/// `error`, `failed`, a status of 400 or more, `ok=False`.
fn names_a_failure(text: &str) -> bool {
    let words = words(text);
    words.iter().any(|w| {
        w.contains("error")
            || w.contains("fail")
            || w.contains("exception")
            || w == "unavailable"
            || (w.len() == 3 && w.starts_with(['4', '5']) && w.chars().all(|c| c.is_ascii_digit()))
    }) || words
        .windows(2)
        .any(|w| matches!(w[0].as_str(), "ok" | "success") && w[1] == "false")
}
