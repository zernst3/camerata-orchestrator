//! The types of a parameter list, brought into one spelling. PostgreSQL tells overloads apart by
//! them, so `drop function f(uuid)` says nothing about `f(text)`.
//!
//! A type that is not known here keeps its own text. Two types are the same only when their texts
//! are, so a spelling nobody listed never makes a statement reach another function.

use super::function_access::split_at_commas;
use super::sql_quotes::quoted_end;

/// The spellings PostgreSQL itself has for one type, with the one used here in front.
const SPELLINGS: &[&[&str]] = &[
    &["int4", "int", "integer"],
    &["int8", "bigint"],
    &["int2", "smallint"],
    &["bool", "boolean"],
    &["float4", "real"],
    &["float8", "double precision", "float"],
    &["numeric", "decimal", "dec"],
    &["varchar", "character varying", "char varying"],
    &[
        "bpchar",
        "character",
        "char",
        "nchar",
        "national character",
        "national char",
    ],
    &["varbit", "bit varying"],
    &["timestamp", "timestamp without time zone"],
    &["timestamptz", "timestamp with time zone"],
    &["time", "time without time zone"],
    &["timetz", "time with time zone"],
];

/// The types of the input parameters in `list`, in order. Names, modes and defaults are left out,
/// and so are `OUT` parameters, which are no part of a function's identity.
pub(super) fn input_types(list: &str) -> Vec<String> {
    split_at_commas(list)
        .into_iter()
        .filter_map(input_type)
        .collect()
}

fn input_type(part: &str) -> Option<String> {
    let mut array = false;
    let mut words = words(part, &mut array);
    match words.first().map(String::as_str) {
        None | Some("out") => return None,
        Some("in" | "inout" | "variadic") if words.len() > 1 => {
            words.remove(0);
        }
        _ => {}
    }
    if words.len() > 1 && words.last().is_some_and(|w| w == "array") {
        words.pop();
        array = true;
    }
    // A type of several words, or a name with its type behind it.
    let whole = words.join(" ");
    let ty = known(&whole).unwrap_or_else(|| {
        let rest = if words.len() > 1 {
            words[1..].join(" ")
        } else {
            whole
        };
        known(&rest).unwrap_or(rest)
    });
    Some(if array { format!("{ty}[]") } else { ty })
}

fn known(text: &str) -> Option<String> {
    let text = text.strip_prefix("pg_catalog.").unwrap_or(text);
    let spelling = SPELLINGS.iter().find(|all| all.contains(&text));
    spelling.map(|all| all[0].to_string())
}

/// The words of a declaration up to its default, in lower case and without lengths. A migration
/// finds a type without a schema in `public` or among PostgreSQL's own.
fn words(part: &str, array: &mut bool) -> Vec<String> {
    let chars: Vec<char> = part.chars().collect();
    let mut plain = String::with_capacity(part.len());
    let mut depth = 0usize;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            let end = quoted_end(&chars, i).unwrap_or(chars.len());
            let text: String = chars[i..end].iter().collect();
            let name = text.trim_matches('"');
            // `"char"` is a type of its own, and so is `"Mood"` beside `mood`.
            let simple = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            let same = name.chars().all(simple) && name != "char";
            plain.push_str(if same { name } else { &text });
            i = end;
            continue;
        }
        match chars[i] {
            '(' | '[' => {
                *array |= chars[i] == '[';
                depth += 1;
                plain.push(' ');
            }
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '=' => break,
            ':' if chars.get(i + 1) == Some(&'=') => break,
            c => plain.extend(c.to_lowercase()),
        }
        i += 1;
    }
    let plain = plain.split_whitespace().take_while(|w| *w != "default");
    plain
        .map(|w| {
            let own = w.strip_prefix("public.");
            let own = own.or_else(|| w.strip_prefix("pg_catalog."));
            own.unwrap_or(w).to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_gives_its_types_in_one_spelling() {
        for (list, types) in [
            ("", vec![]),
            ("p_id UUID, p_n int default 3", vec!["uuid", "int4"]),
            ("timestamp(3) with time zone", vec!["timestamptz"]),
            (
                "p_at timestamp (3) with time zone = now()",
                vec!["timestamptz"],
            ),
            ("out total int, inout p text", vec!["text"]),
            ("text[], int [3]", vec!["text[]", "int4[]"]),
            ("p app.mood, q public.mood", vec!["app.mood", "mood"]),
            ("\"char\", char", vec!["\"char\"", "bpchar"]),
            ("p orders.id%type", vec!["orders.id%type"]),
        ] {
            assert_eq!(input_types(list), types, "{list}");
        }
    }

    #[test]
    fn broken_lists_never_panic() {
        for list in [
            "(", "\"", "p \"", "[", ", ,", "ä ö[", "=", "variadic", "p (",
        ] {
            let _ = input_types(list);
        }
    }
}
