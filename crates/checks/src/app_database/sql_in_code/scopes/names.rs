//! The names in an expression, and which table each one asks.

use std::ops::Range;

use super::*;

impl<'t> Reader<'t> {
    /// The names in a value, a condition or a list.
    pub(super) fn expression(
        &mut self,
        range: Range<usize>,
        scope: &Scope<'_>,
        named: &Named,
        given: Given,
    ) {
        let end = range.end;
        let mut i = range.start;
        while i < end {
            if self.is_sign(i, '(') {
                let close = self.close(i, end);
                if self.is_query(i + 1) {
                    self.query(i + 1..close, named, Some(scope));
                    i = close + 1;
                    continue;
                }
                if self.before(i, &["cast", "try_cast", "convert"]) {
                    // `cast(total as numeric(10, 2))`, `convert(total, char)`, `convert(a using b)`
                    let is_type = |i: usize| {
                        self.is(i, &["as", "using"])
                            || (self.is_sign(i, ',') && !self.is(i + 1, &["cast"]))
                    };
                    let value = self.next(i + 1..close, is_type).unwrap_or(close);
                    self.expression(i + 1..value, scope, named, given);
                    i = close + 1;
                    continue;
                }
                if self.before(i, WITH_A_UNIT) && self.is(i + 1, UNITS) {
                    let is_unit = self.is_sign(i + 2, ',') || self.is(i + 2, &["from"]);
                    i += if is_unit { 3 } else { 1 };
                    continue;
                }
                i += 1;
                continue;
            }
            if self.is_cast(i) {
                i = self.type_end(i + 2, end);
                continue;
            }
            // `interval 7 day`
            if self.is(i, &["interval"]) && self.at(i + 1).is_some() {
                let is_unit = self.name(i + 2).is_some() && !self.is_sign(i + 1, '(');
                i += if is_unit { 3 } else { 1 };
                continue;
            }
            // `a collate nocase`, `sum(a) over w`, `window w as (...)`
            if self.is(i, &["collate", "over"])
                || self.is(i + 1, &["as"]) && self.is_sign(i + 2, '(')
            {
                i += if self.is_sign(i + 1, '(') { 1 } else { 2 };
                continue;
            }
            i = self.name_at(i, end, scope, given);
        }
    }

    /// One name in an expression. Gives where to go on.
    pub(super) fn name_at(
        &mut self,
        i: usize,
        end: usize,
        scope: &Scope<'_>,
        given: Given,
    ) -> usize {
        // `:id`, `@id`, `$id`, `(o.address).city`
        let is_marked = i > 0
            && ['.', ':', '@', '$']
                .iter()
                .any(|sign| self.is_sign(i - 1, *sign))
            && !(self.is_sign(i - 1, ':') && self.all[i - 1].span.end < self.all[i].span.start);
        if self.is_hole(i) {
            self.found.has_open_parts |= !self.is_value(i);
            return i + 1 + 2 * usize::from(self.is_sign(i + 1, '.'));
        }
        let Some(name) = self.name(i) else {
            return i + 1;
        };
        if self.is_sign(i + 1, '.') && i + 1 < end {
            if self.is_hole(i + 2) {
                self.found.has_open_parts = true;
                return i + 3;
            }
            let Some(second) = self.any_name(i + 2) else {
                // `o.*`
                return i + 3;
            };
            if self.is_sign(i + 3, '.') {
                // `shop.orders.total`
                if let Some(third) = self.any_name(i + 4).filter(|_| !self.is_sign(i + 5, '(')) {
                    self.ask_table(scope, &Name::new(name, second), third);
                }
                return i + 5;
            }
            if !self.is_sign(i + 3, '(') && !is_marked {
                self.ask_of(scope, name, second);
            }
            return i + 3;
        }
        let is_a_call = self.is_sign(i + 1, '(') && i + 1 < end;
        // `date '2026-01-01'`, `array[1]`
        let is_a_type = matches!(self.at(i + 1).map(|s| &s.token), Some(Token::Text));
        // `make_interval(secs => 5)`, `make_interval(secs := 5)`
        let is_an_argument = (self.is_sign(i + 1, '=') && self.is_sign(i + 2, '>'))
            || (self.is_sign(i + 1, ':') && self.is_sign(i + 2, '='));
        if is_marked || is_a_call || is_a_type || is_an_argument || self.is_a_word(i) {
            return i + 1;
        }
        let is_text = self.quotes_texts && self.text[self.all[i].span.clone()].starts_with('"');
        if is_text && self.is_value(i) {
            return i + 1;
        }
        let is_given = given != Given::No && scope.given.contains(name);
        if is_given && given == Given::Yes {
            return i + 1;
        }
        // `user` alone is the one who asks, in PostgreSQL.
        let is_open = is_text || is_given || self.is(i, &["user"]) || self.is_no_place(i, end);
        self.ask(scope, name, is_open);
        i + 1
    }

    /// Whether no column can stand here, so that the name is a word of a database that this reader
    /// does not know: `total rollup`, `a b c`.
    fn is_no_place(&self, i: usize, end: usize) -> bool {
        let is_unknown = |i: usize| {
            self.word(i)
                .is_some_and(|word| !WORDS.contains(&word) && !self.is_a_word(i))
        };
        let is_quoted = |i: usize| matches!(self.at(i).map(|s| &s.token), Some(Token::Quoted(_)));
        let ends = |i: usize| {
            is_unknown(i)
                || is_quoted(i)
                || matches!(self.at(i).map(|s| &s.token), Some(Token::Text))
                || self.is_sign(i, ')')
                || self.is_sign(i, ']')
        };
        let follows = i > 0 && !self.is_hole(i - 1) && ends(i - 1);
        follows || i + 1 < end && is_unknown(i + 1) && !self.is_hole(i + 1)
    }

    /// Whether a word that may be the name of a column has a meaning of its own here.
    pub(super) fn is_a_word(&self, i: usize) -> bool {
        let next = |words: &[&str]| self.is(i + 1, words);
        let before = |words: &[&str]| self.before(i, words);
        let has_two_sides = || {
            let ends = i > 0
                && match &self.all[i - 1].token {
                    Token::Quoted(_) | Token::Text => true,
                    Token::Word(word) => !WORDS.contains(&word.as_str()),
                    Token::Sign(sign) => matches!(sign, ')' | ']'),
                };
            ends && (self.any_name(i + 1).is_some() || self.is_sign(i + 1, '('))
        };
        match self.word(i) {
            Some("at") => next(&["time"]),
            Some("time") => before(&["at"]) || next(&["zone"]),
            Some("zone") => before(&["time"]),
            Some("current") => next(&["row"]),
            Some("range" | "groups") => next(&["between", "unbounded", "current"]),
            Some("exclude") => next(&["current", "no", "group", "ties"]),
            Some("no") => next(&["others"]),
            Some("ties" | "others") => before(&["exclude", "no"]),
            Some("boolean") => next(&["mode"]),
            Some("mode") => before(&["boolean", "language", "share"]),
            Some("share") => before(&["in", "for", "key"]),
            Some("lock") => next(&["in"]) && self.is(i + 2, &["share"]),
            Some("grouping") => next(&["sets"]),
            Some("sets") => before(&["grouping"]),
            Some("rollup" | "cube") => before(&["with"]),
            Some("separator") => matches!(self.at(i + 1).map(|s| &s.token), Some(Token::Text)),
            Some("skip" | "locked" | "nowait") => {
                before(&["skip", "update", "share"]) || next(&["locked"])
            }
            Some("language") => next(&["mode"]),
            Some("ordinality") => before(&["with"]),
            Some("sounds") => next(&["like"]),
            Some("array") => self.is_sign(i + 1, '['),
            Some("binary") => self.name(i + 1).is_some(),
            Some("div" | "mod") => has_two_sides(),
            _ => false,
        }
    }

    /// Whether what stands at `i` is a value: `total > ${min}`, `in (${ids})`.
    pub(super) fn is_value(&self, i: usize) -> bool {
        let Some(before) = i.checked_sub(1) else {
            return false;
        };
        match &self.all[before].token {
            Token::Sign(sign) => {
                matches!(
                    sign,
                    '=' | '<'
                        | '>'
                        | '('
                        | '+'
                        | '-'
                        | '*'
                        | '/'
                        | '|'
                        | '%'
                        | '['
                        | '~'
                        | ':'
                        | '$'
                ) || (*sign == ',' && self.depth_at(i) > 0)
            }
            Token::Word(word) => {
                matches!(
                    word.as_str(),
                    "limit"
                        | "offset"
                        | "like"
                        | "ilike"
                        | "between"
                        | "interval"
                        | "in"
                        | "then"
                        | "else"
                        | "values"
                        | "top"
                        | "array"
                ) || (word == "and" && self.before(before.saturating_sub(1), &["between"]))
            }
            Token::Quoted(_) | Token::Text => false,
        }
    }

    pub(super) fn depth_at(&self, i: usize) -> usize {
        let signs = self.all[..i].iter().map(|s| &s.token);
        signs.fold(0, |depth, token| match token {
            Token::Sign('(' | '[') => depth + 1,
            Token::Sign(')' | ']') => depth.saturating_sub(1),
            _ => depth,
        })
    }

    /// A name without a table.
    pub(super) fn ask(&mut self, scope: &Scope<'_>, name: &str, is_open: bool) {
        if self.is_part {
            // The tables around the text are not here.
            self.found.has_open_parts = true;
            return;
        }
        let mut of: Vec<Name> = Vec::new();
        let (mut is_open, mut has_rows) = (is_open, false);
        let mut at = Some(scope);
        while let Some(scope) = at {
            for source in scope.sources.iter().filter(|s| s.by != "excluded") {
                if source.columns.names.contains(name) || source.by == name {
                    return;
                }
                is_open |= source.columns.is_open;
                of.extend(source.columns.of.iter().cloned());
            }
            is_open |= scope.is_open;
            has_rows |= !scope.sources.is_empty();
            at = scope.up;
        }
        if of.is_empty() && has_rows && !is_open && self.may_be_missing(name) {
            self.found.not_given.insert(name.to_string());
        }
        self.push(name, of, is_open);
    }

    /// `o.total`
    pub(super) fn ask_of(&mut self, scope: &Scope<'_>, by: &str, name: &str) {
        let mut at = Some(scope);
        let mut is_open = false;
        while let Some(scope) = at {
            // A name that two sources have says nothing.
            let mut own = scope.sources.iter().filter(|s| s.by == by);
            if let Some(source) = own.next() {
                let is_one = own.all(|other| other.columns.of == source.columns.of);
                if is_one && !source.columns.names.contains(name) {
                    let of = source.columns.of.clone();
                    let is_open = source.columns.is_open;
                    if of.is_empty() && !is_open && self.may_be_missing(name) {
                        self.found.not_given.insert(format!("{by}.{name}"));
                    }
                    self.push(name, of, is_open);
                }
                return;
            }
            // `orders.total` of `shop.orders`, and a function or a column with parts.
            is_open |= scope.is_open || scope.sources.iter().any(|s| s.columns.is_open);
            at = scope.up;
        }
        let is_ours = !["excluded", "new", "old", "inserted", "deleted"].contains(&by);
        if is_ours && !is_open && !self.rows.contains(by) && self.may_be_missing(name) {
            self.found.not_given.insert(format!("{by}.{name}"));
        }
    }

    /// `shop.orders.total`
    pub(super) fn ask_table(&mut self, scope: &Scope<'_>, table: &Name, name: &str) {
        let mut at = Some(scope);
        while let Some(scope) = at {
            let mut own = scope.sources.iter();
            if own.any(|s| s.columns.of.first() == Some(table)) {
                return self.push(name, vec![table.clone()], false);
            }
            at = scope.up;
        }
    }

    fn may_be_missing(&self, name: &str) -> bool {
        !name.contains(HOLE) && !name.is_empty() && !ALWAYS_THERE.contains(&name)
    }

    pub(super) fn push(&mut self, name: &str, of: Vec<Name>, is_open: bool) {
        if of.is_empty() || !self.may_be_missing(name) {
            return;
        }
        let mut known = BTreeSet::new();
        let of = of.into_iter().filter(|table| known.insert(table.clone()));
        self.found.asks.insert(Ask {
            name: name.to_string(),
            of: of.collect(),
            is_open,
        });
    }
}
