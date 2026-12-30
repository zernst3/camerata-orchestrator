//! Whether the code asks that a setting is there: on the way to the place that needs it, or when a file is
//! loaded before it, by a condition or by a schema that stops the app.

use std::ops::Range;

use regex::Regex;

use super::conditions::{conditions, is_caught, leaves, Condition};
use super::judge::Judge;
use super::made::{calls_in, Call};
use super::source::Source;

impl Judge<'_> {
    /// Whether a file that runs before the code of `reads` fails when a setting isn't there.
    pub(super) fn is_asked_at_the_start(&self, name: &str, reads: &Source) -> bool {
        let own = regex::escape(name);
        let typed = format!(r#"\b{own}\b["']?\s*:\s*(?:str\b|SecretStr|(?:z|v|yup|Joi)\.)"#);
        let alias = format!(r"(\w+)\s*(?::[^=\n]*)?=\s*[\w.]*\b{own}\b\s*(?:;|\n|$)");
        let (Ok(typed), Ok(alias)) = (Regex::new(&typed), Regex::new(&alias)) else {
            return false;
        };
        let asks = |path: &str, text: &str| {
            let source = Source::of(path, text);
            let mut fields = typed.find_iter(&source.code);
            if fields.any(|field| is_stopped_by_a_schema(&source, field.start())) {
                return true;
            }
            // `const key = process.env.HOOK_KEY; if (!key) throw ...`
            let mut names = vec![name.to_string()];
            let hits = alias
                .captures_iter(&source.bare)
                .filter_map(|hit| hit.get(1));
            let hits = hits.filter(|hit| source.around(hit.start()).is_empty());
            names.extend(hits.map(|hit| hit.as_str().to_string()));
            conditions(&source).iter().any(|one| {
                throws_at_the_top(&source, one)
                    && names.iter().any(|name| asks_for(&source, one, name))
            })
        };
        let all = self.suppliers.starts.before(self.code, reads);
        let is_asked = |files: &Vec<&(String, String)>| {
            let mut files = files.iter().filter(|(_, text)| text.contains(name));
            files.any(|(path, text)| asks(path, text))
        };
        !all.is_empty() && all.iter().all(is_asked)
    }
}

/// Whether the code at `at` runs whenever the file is loaded, with nothing around it.
fn is_at_the_top(source: &Source, at: usize) -> bool {
    source.around(at).is_empty()
        && source.block(at).is_none()
        && !(source.by_indent && source.indent(at) > 0)
        && !conditions(source).iter().any(|one| one.then.contains(&at))
}

fn throws_at_the_top(source: &Source, one: &Condition) -> bool {
    is_at_the_top(source, one.range.start) && leaves(source, &one.then) == Some(true)
}

/// The field of a schema that begins at `at`, without its neighbours in the same line.
fn field_at(source: &Source, at: usize) -> Range<usize> {
    let mut depth = 0usize;
    let end = source.bare[at..].find(|sign| {
        match sign {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return true,
            ')' | ']' | '}' => depth -= 1,
            '\n' => return depth == 0 && source.by_indent,
            _ => return depth == 0 && matches!(sign, ',' | ';'),
        }
        false
    });
    at..end.map_or(source.bare.len(), |end| at + end)
}

/// Whether a field of a schema has to be there and not empty. Joi and yup take a missing one, unless it
/// is said to be required, and then an empty one is none.
fn has_to_be_filled(field: &str) -> bool {
    const MAY_LACK: &[&str] = &[
        "ptional",
        "None",
        "nullish",
        "nullable",
        ".or(",
        "union",
        "coerce",
        "preprocess",
        "catch(",
        "default",
        ".allow(",
        "empty(''",
        "empty(\"\"",
    ];
    let filled = r#"\.(?:min|length)\(\s*[1-9]|\.nonempty\(|\bnonEmpty\(|min(?:L|_l)ength\s*[(=]\s*[1-9]|:\s*(?:yup|Joi)\..*\.required\("#;
    !MAY_LACK.iter().any(|word| field.contains(word))
        && Regex::new(filled).is_ok_and(|look| look.is_match(field))
}

/// Whether the app stops when it is loaded and the field at `at` of a schema isn't filled.
fn is_stopped_by_a_schema(source: &Source, at: usize) -> bool {
    if !has_to_be_filled(&source.code[field_at(source, at)]) {
        return false;
    }
    if source.by_indent {
        return is_made_at_the_top(source, at);
    }
    let own = source.statement(at);
    let text = &source.code[own.clone()];
    const LOOSE: &[&str] = &[
        ".partial(",
        ".deepPartial(",
        ".omit(",
        ".pick(",
        ".catch(",
        ".or(",
        "union(",
        "optional(z",
        "skipValidation",
        "onValidationError",
    ];
    if LOOSE.iter().any(|word| text.contains(word)) {
        return false;
    }
    let calls = calls_in(source, &own);
    // `createEnv({ server: { HOOK_SECRET: ... } })`
    let makes = |call: &&Call| matches!(call.chain.as_str(), "createEnv" | "cleanEnv");
    let mut makers = calls.iter().filter(makes);
    if makers.any(|call| call.open < at && at < call.close && runs_always(source, call)) {
        return true;
    }
    // `z.object({ ... }).parse(process.env)`
    let mut behind = calls.iter().filter(|call| call.open > at);
    if behind.any(|call| stops(source, call)) {
        return true;
    }
    // `const schema = z.object({ ... })`, and `schema.parse(process.env)` somewhere.
    let Some(name) = name_of(source, &own) else {
        return false;
    };
    let all = calls_in(source, &(0..source.bare.len()));
    let mut all = all
        .iter()
        .filter(|call| call.chain == format!("{name}.{}", call.last()));
    all.any(|call| stops(source, call))
}

/// `Settings()` at the top of a file of Python, for the class around `at`.
fn is_made_at_the_top(source: &Source, at: usize) -> bool {
    let Ok(look) = Regex::new(r"(?m)^class\s+(\w+)\s*\([^)\n]*BaseSettings[^)\n]*\)\s*:") else {
        return false;
    };
    let before = look.captures_iter(&source.bare[..at]).last();
    let Some((whole, name)) = before.and_then(|hit| Some((hit.get(0)?, hit.get(1)?))) else {
        return false;
    };
    let mut between = source.bare[whole.end()..at].lines().skip(1);
    let is_in_it = between.all(|line| line.trim().is_empty() || line.starts_with([' ', '\t']));
    let all = calls_in(source, &(at..source.bare.len()));
    let mut all = all.iter().filter(|call| call.chain == name.as_str());
    is_in_it && all.any(|call| runs_always(source, call))
}

/// The name that a statement gives its value: `const schema = ...`.
fn name_of(source: &Source, statement: &Range<usize>) -> Option<String> {
    let look = Regex::new(r"^\s*(?:export\s+)?(?:const|let|var)\s+(\w+)\s*(?::[^=]*)?=").ok()?;
    let hit = look.captures(&source.bare[statement.clone()])?;
    Some(hit[1].to_string())
}

/// Whether a call runs at the top of a file, with no `&&`, `?` or `if` before it.
fn runs_always(source: &Source, call: &Call) -> bool {
    let from = source.statement(call.start).start.min(call.start);
    let mut depth = 0usize;
    let before: String = source.bare[from..call.start]
        .chars()
        .filter(|sign| {
            match sign {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                _ => return depth == 0,
            }
            false
        })
        .collect();
    let mut words = super::source::words(&before);
    is_at_the_top(source, call.start)
        && !["&&", "||", "?", "=>"]
            .iter()
            .any(|sign| before.contains(sign))
        && !words.any(|word| matches!(word, "if" | "else" | "for" | "while" | "try" | "case"))
}

/// Whether a look at all settings throws when one is wrong, or its answer is asked for and does.
fn stops(source: &Source, call: &Call) -> bool {
    let looked = source.bare[call.open + 1..call.close].trim();
    if looked.trim_end_matches(',') != "process.env" || !runs_always(source, call) {
        return false;
    }
    match call.last() {
        "parse" => true,
        "safeParse" => name_of(source, &source.statement(call.start)).is_some_and(|name| {
            conditions(source).iter().any(|one| {
                one.range.start > call.close
                    && throws_at_the_top(source, one)
                    && source.bare[one.range.clone()].contains(&format!("!{name}.success"))
                    && asks_for(source, one, "success")
            })
        }),
        _ => false,
    }
}

/// Whether a condition holds when nothing stands behind `name`.
fn asks_for(source: &Source, one: &Condition, name: &str) -> bool {
    let asked = &source.code[one.range.clone()];
    let own = regex::escape(name);
    // One that is there and empty equals an empty one too.
    let is_empty = format!(r#"\b{own}\b["'\]]*\s*(?:===?|is)\s*(?:""|'')"#);
    // `!!key` holds when it is there.
    let negated =
        format!(r#"(?:(?:^|[^!\s])\s*!|\bnot\s+)\s*(?:[\w.]+(?:\.|\[["']))?{own}(?:[^.\w\[(]|$)"#);
    let is_missing = format!(r#"\b{own}\b["'\]]*\s*(?:===?|is)\s*(?:undefined|null|None)"#);
    let is = |look: &str| Regex::new(look).is_ok_and(|look| look.is_match(asked));
    !one.is_turned
        && !asked.contains("&&")
        && !asked.contains(" and ")
        && (is(&negated) || is(&is_empty) && is(&is_missing))
}

/// Whether the function around `at` has left before when nothing stands behind `name`.
pub(super) fn is_asked_before(source: &Source, name: &str, at: usize) -> bool {
    let all = conditions(source);
    let is_on_the_way = |one: &Condition| {
        let start = one.range.start;
        let around = source.around(start);
        let Some(function) = around.first().map(|f| f.range.clone()) else {
            return false;
        };
        // No branch, callback or `try` ends between the two.
        let block = source.block(start);
        let mut others = all.iter().filter(|other| other.then.contains(&start));
        start < at
            && function.contains(&at)
            && block.is_none_or(|block| block.open < at && at < block.close)
            && others.all(|other| other.then.contains(&at))
            && !(source.by_indent && is_caught(source, start, function.start))
    };
    all.iter().any(|one| {
        asks_for(source, one, name) && leaves(source, &one.then).is_some() && is_on_the_way(one)
    })
}
