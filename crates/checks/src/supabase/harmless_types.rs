//! The PostgreSQL types whose text can't carry SQL.
//!
//! A number, a yes or no, an id, a date or a time is written with characters that end no
//! statement. The names of database objects (`regclass` and its relatives) are written ready for
//! use: "the output functions will use double quotes if needed to make the output be a valid SQL
//! identifier" (<https://www.postgresql.org/docs/current/datatype-oid.html>). So such a value is
//! as safe in a query string as a quoted one, until its text is changed.
//!
//! Every other type counts as able to carry SQL: text of all kinds, `name`, `json`, arrays,
//! `%TYPE` and any type of the project's own.

use super::sql_quotes::code_chars;

const HARMLESS: &[&str] = &[
    // Whole numbers.
    "smallint",
    "integer",
    "bigint",
    "int",
    "int2",
    "int4",
    "int8",
    // Other numbers.
    "numeric",
    "decimal",
    "real",
    "double precision",
    "float",
    "float4",
    "float8",
    // Yes or no, and ids.
    "boolean",
    "bool",
    "uuid",
    // Dates and times.
    "date",
    "interval",
    "time",
    "time with time zone",
    "time without time zone",
    "timetz",
    "timestamp",
    "timestamp with time zone",
    "timestamp without time zone",
    "timestamptz",
    // Names of database objects.
    "oid",
    "regclass",
    "regcollation",
    "regconfig",
    "regdictionary",
    "regnamespace",
    "regoper",
    "regoperator",
    "regproc",
    "regprocedure",
    "regrole",
    "regtype",
];

/// Whether `declaration` starts with such a type. What may follow it in a parameter list or a
/// `DECLARE` (`DEFAULT ...`, `:= ...`, `NOT NULL`) is left out. Never panics.
pub(super) fn is_harmless(declaration: &str) -> bool {
    let value = code_chars(declaration).find(|&(_, c)| c == '=');
    let ty = &declaration[..value.map_or(declaration.len(), |(i, _)| i)];
    let mut plain = String::with_capacity(ty.len());
    let mut depth = 0i32;
    for c in ty.trim_end().trim_end_matches(':').chars() {
        match c {
            '(' => depth += 1,
            // `timestamp(3) with time zone`: the length says nothing about the type.
            ')' => {
                depth -= 1;
                plain.push(' ');
            }
            '"' => {}
            _ if depth == 0 => plain.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    let words: Vec<&str> = plain
        .split_whitespace()
        .take_while(|w| !matches!(*w, "default" | "not"))
        .collect();
    let ty = words.join(" ");
    HARMLESS.contains(&ty.strip_prefix("pg_catalog.").unwrap_or(&ty))
}
