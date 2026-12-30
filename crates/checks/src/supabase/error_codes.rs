//! Which handler of a plpgsql block gets the error of a `raise`. PostgreSQL goes by the code: a
//! name (`raise_exception`) is one code (`P0001`), and a code that ends with three zeros stands for
//! its whole class.

use super::last_values::MESSAGES;
use super::query_text::walk;

/// The names a function is likely to use, all of the class `P0`, and those of whole classes.
const CODES: &[(&str, &str)] = &[
    ("plpgsql_error", "p0000"),
    ("raise_exception", "p0001"),
    ("no_data_found", "p0002"),
    ("too_many_rows", "p0003"),
    ("assert_failure", "p0004"),
    ("syntax_error_or_access_rule_violation", "42000"),
    ("insufficient_privilege", "42501"),
    ("undefined_table", "42p01"),
    ("undefined_function", "42883"),
    ("integrity_constraint_violation", "23000"),
    ("not_null_violation", "23502"),
    ("foreign_key_violation", "23503"),
    ("unique_violation", "23505"),
    ("check_violation", "23514"),
    ("data_exception", "22000"),
    ("division_by_zero", "22012"),
    ("invalid_parameter_value", "22023"),
    ("invalid_text_representation", "22p02"),
    ("invalid_authorization_specification", "28000"),
    ("invalid_password", "28p01"),
    ("feature_not_supported", "0a000"),
    ("transaction_rollback", "40000"),
    ("object_not_in_prerequisite_state", "55000"),
    ("operator_intervention", "57000"),
    ("query_canceled", "57014"),
];

/// An error by its code, its name or both, in small letters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Condition {
    code: Option<String>,
    name: Option<String>,
}

impl Condition {
    fn of(word: &str) -> Self {
        let known = CODES
            .iter()
            .find(|(name, code)| [*name, *code].contains(&word));
        if let Some((name, code)) = known {
            return Self {
                code: Some((*code).to_string()),
                name: Some((*name).to_string()),
            };
        }
        let is_code = word.len() == 5 && word.bytes().any(|b| b.is_ascii_digit());
        // A code of PostgreSQL's own language that is not above has no name.
        let is_name = !is_code || word.starts_with("p0");
        Self {
            code: is_code.then(|| word.to_string()),
            name: is_name.then(|| word.to_string()),
        }
    }

    /// Whether a handler for `self` gets the error `raised`. What the two don't tell counts as yes.
    fn gets(&self, raised: &Self) -> bool {
        let class = self.code.as_deref().and_then(|c| c.strip_suffix("000"));
        match (&self.code, &raised.code) {
            (Some(own), Some(code)) => {
                own == code || class.is_some_and(|class| code.starts_with(class))
            }
            _ if class.is_some() => true,
            _ => match (&self.name, &raised.name) {
                (Some(own), Some(name)) => own == name,
                _ => true,
            },
        }
    }
}

/// The quoted text that `rest` starts with, behind an `=` or `:=`.
fn quoted(rest: &str) -> Option<&str> {
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '='));
    rest.strip_prefix('\'')?.split('\'').next()
}

/// The error that a `raise` in small letters makes. `None` when the code does not show it.
fn raised_by(raise: &str) -> Option<Condition> {
    let mut own = None;
    let mut by_option = None;
    let mut options = false;
    walk(raise, |at, depth, word| {
        let rest = &raise[at + word.len()..];
        if options {
            if depth == 0 && word == "errcode" {
                by_option = Some(quoted(rest).map(Condition::of));
            }
        } else if word == "using" {
            options = true;
        } else if word == "sqlstate" {
            own = quoted(rest).map(Condition::of);
        } else if !["raise", "exception"].contains(&word) && !MESSAGES.contains(&word) {
            // Behind a message stand its values.
            if own.is_none() && !raise[..at].contains('\'') {
                own = Some(Condition::of(word));
            }
        }
        by_option.is_none()
    });
    let again = raise.trim() == "raise";
    by_option.unwrap_or_else(|| {
        let plain = (!again).then(|| Condition::of("raise_exception"));
        own.or(plain)
    })
}

/// Whether the handler `when errors then` gets the error that `raise` makes, both in small letters.
pub(super) fn catches(errors: &str, raise: &str) -> bool {
    let raised = raised_by(raise);
    let mut gets = false;
    walk(errors, |at, _, word| {
        let condition = match word {
            "when" | "or" => return true,
            "sqlstate" => quoted(&errors[at + word.len()..]).map(Condition::of),
            _ => Some(Condition::of(word)),
        };
        gets = word == "others"
            || raised
                .as_ref()
                .is_none_or(|raised| condition.is_none_or(|condition| condition.gets(raised)));
        !gets
    });
    gets
}
