//! What a `CREATE FUNCTION` says of its arguments.

use camerata_api_types::app_database::{Argument, Name};

use super::super::tokens::{listed, Cursor, Spanned, Token};
use super::{is_word, NewFunction, NewRows};
use crate::supabase::parameter_types::input_types;

pub(super) fn new_function(name: Name, text: &str, list: &[Spanned]) -> NewFunction {
    let inside = match list {
        [first, .., last] => &text[first.span.start..last.span.end],
        [only] => &text[only.span.clone()],
        [] => "",
    };
    let arguments: Vec<Argument> = listed(list).into_iter().filter_map(argument).collect();
    let types = input_types(inside);
    let whole_body = ["json", "jsonb", "text", "bytea", "xml"];
    let takes_any = matches!(arguments.as_slice(), [only] if only.name.is_none())
        && types
            .first()
            .is_some_and(|t| whole_body.contains(&t.as_str()));
    NewFunction {
        name,
        arguments,
        takes_any,
        types,
        gives: None,
    }
}

/// What stands behind the arguments: `returns setof orders`, `returns table (id uuid)`.
pub(super) fn gives(at: &mut Cursor<'_>, schema: &str) -> Option<NewRows> {
    if !at.take(&["returns"]) {
        return None;
    }
    if at.take(&["table"]) {
        let columns = listed(at.group()?).into_iter();
        let columns: Option<Vec<String>> = columns.map(|one| Cursor::new(one).name()).collect();
        return columns.map(NewRows::With);
    }
    at.take(&["setof"]);
    at.qualified(schema).map(NewRows::Of)
}

/// `None` for an argument that a caller gives no value for.
fn argument(list: &[Spanned]) -> Option<Argument> {
    let mut at = Cursor::new(list);
    if at.take(&["out"]) {
        return None;
    }
    let mut optional = list
        .iter()
        .any(|s| is_word(s, "default") || s.token == Token::Sign('='));
    // `in`, `inout` and `variadic` are words that no argument may be called without quotes.
    if at.take(&["variadic"]) {
        optional = true;
    }
    at.take_one_of(&["in", "inout"]);
    let mut after = at;
    let name = after.name();
    // A name is followed by its type. A type alone is followed by nothing, its length, a default,
    // the mark of a list, or the rest of its own name.
    let followed = match after.rest().first().map(|s| &s.token) {
        Some(Token::Quoted(_)) => true,
        Some(Token::Word(word)) => word != "default" && word != "array",
        Some(Token::Sign(_) | Token::Text) | None => false,
    };
    let two_words = [
        ["double", "precision"],
        ["character", "varying"],
        ["bit", "varying"],
        ["national", "character"],
        ["timestamp", "with"],
        ["timestamp", "without"],
        ["time", "with"],
        ["time", "without"],
        ["interval", "year"],
        ["interval", "day"],
    ];
    let is_type = two_words.iter().any(|pair| at.clone().take(pair));
    Some(Argument {
        name: name.filter(|_| followed && !is_type),
        optional,
    })
}
