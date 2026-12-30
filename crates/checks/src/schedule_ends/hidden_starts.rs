//! Rules of Next.js whose address begins with a setting: `${base}/ingest/:path*`. What stands in
//! front isn't shown, and the rest still says which addresses the rule can't take.

use super::form::{Does, Rule};
use super::vercel::source_pattern;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::Place;

/// Lists in lists that are followed.
const MAX_DEEP: usize = 4;

/// The rules of `config`, those with a hidden start too, or `None` when a rule isn't read, so that
/// it may take any address.
pub(super) fn read(program: &Program<'_>, config: At) -> Option<Vec<Rule>> {
    let mut found = Vec::new();
    for (key, does) in [("rewrites", Does::HandOn), ("redirects", Does::NotShown)] {
        if matches!(slot(program, config, key), Slot::Absent) {
            continue;
        }
        let Value::Code(function) = program.member_of(Value::Code(config), key) else {
            return None;
        };
        let returns = match is_function(program.kind(function)) {
            true => program.returns(function),
            false => return None,
        };
        if returns.is_empty() {
            return None;
        }
        for at in returns {
            list(program, at, does, &mut found, MAX_DEEP)?;
        }
    }
    Some(found)
}

fn list(program: &Program<'_>, at: At, does: Does, out: &mut Vec<Rule>, left: usize) -> Option<()> {
    let left = left.checked_sub(1)?;
    let Value::Code(value) = program.value(at) else {
        return None;
    };
    let tree = &program.module(value.file)?.tree;
    let here = |node| At {
        file: value.file,
        node,
    };
    match tree.kind(value.node) {
        "array" => {
            for item in tree.children(value.node) {
                if tree.is(item, "spread_element") {
                    list(program, here(tree.children(item).next()?), does, out, left)?;
                    continue;
                }
                let Value::Code(entry) = program.value(here(item)) else {
                    return None;
                };
                let Slot::Code(source) = slot(program, entry, "source") else {
                    return None;
                };
                let Value::Code(source) = program.value(source) else {
                    return None;
                };
                // The server's own reader stops at the first hidden start, so a plain text after it is
                // read here.
                let text = program.text(source);
                let from = match program.kind(source) {
                    "string" => source_pattern(text.trim_matches(['"', '\''])).0,
                    kind => hidden(kind, text)?,
                };
                let plain = |at: At| {
                    let is_plain = program.kind(at) == "string";
                    is_plain.then(|| program.text(at).trim_matches(['"', '\'']))
                };
                let destination = match slot(program, entry, "destination") {
                    Slot::Code(at) => match program.value(at) {
                        Value::Code(at) => plain(at),
                        _ => None,
                    },
                    _ => None,
                };
                out.push(Rule {
                    from,
                    exact: false,
                    conditional: true,
                    does,
                    way: super::sent_on::way(plain(source), destination),
                    place: Place::of(program, entry),
                });
            }
            Some(())
        }
        "object" => {
            for key in ["beforeFiles", "afterFiles", "fallback"] {
                match slot(program, value, key) {
                    Slot::Absent => {}
                    Slot::Code(at) => list(program, at, does, out, left)?,
                    _ => return None,
                }
            }
            Some(())
        }
        _ => None,
    }
}

/// What `${base}/ingest/:path*` and `base + "/ingest/:path*"` take.
fn hidden(kind: &str, text: &str) -> Option<Pattern> {
    let rest = match kind {
        "template_string" => {
            let text = text.trim_matches('`');
            match text.strip_prefix("${") {
                Some(after) => after.split_once('}')?.1,
                None => text,
            }
        }
        "binary_expression" => {
            let (_, rest) = text.split_once('+')?;
            let rest = rest.trim();
            let inner = rest.strip_prefix(['"', '\''])?.strip_suffix(['"', '\''])?;
            (!inner.contains(['"', '\'', '+'])).then_some(inner)?
        }
        _ => return None,
    };
    // Something else that is hidden, or no word at all, says nothing.
    if rest.contains('$') || !rest.starts_with('/') {
        return None;
    }
    let (Pattern(parts), _) = source_pattern(rest);
    let has_word = parts.iter().any(|part| matches!(part, Part::Text(_)));
    let all = std::iter::once(Part::ManyOrNone).chain(parts);
    has_word.then(|| Pattern(all.collect()))
}
