//! What the two sides of a comparison are. A signature proves something when one side is made over the
//! message with a secret of the app, and the other is what was sent. A name says neither: a secret with
//! a word beside it, `process.env.SECRET || 'dev'`, is one that everybody knows.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::asked::is_asked_before;
use super::checkers::{is_a_message, is_a_public_key, throws_for_a_signature};
use super::helpers::Checks;
use super::made::{calls_in, given, regex, root_of, values, As, Call, Given};
use super::origin::{covers, is_a_setting, is_known, is_loud};
use super::settings::{read_by_name, SETTINGS};
use super::source::{parts, words, Function, Source};

/// Names and functions that stand for one another are followed so far.
const DEEPEST: usize = 7;

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    regex(cell, look).is_some_and(|look| look.is_match(text))
}

/// Where a piece of code stands, with the call that hands it its parameters.
pub(super) struct Scope<'s> {
    pub source: &'s Source,
    range: Range<usize>,
    /// The parameters as they are written: `{ body, sig }` is one.
    params: Vec<String>,
    from: Option<(&'s Scope<'s>, &'s Call)>,
    /// Nobody looks at the caller here: somebody else does.
    pub trusts: bool,
}

impl<'s> Scope<'s> {
    /// The code around `at`, without its caller.
    pub fn at(source: &'s Source, at: usize, trusts: bool) -> Self {
        let around = source.around(at);
        let head = |f: &&Function| params_of(source, f);
        Self {
            source,
            range: around
                .last()
                .map_or(0..source.bare.len(), |f| f.range.clone()),
            params: around.iter().flat_map(head).collect(),
            from: None,
            trusts,
        }
    }

    /// A function, as one call calls it.
    pub fn of(
        source: &'s Source,
        function: &Function,
        from: Option<(&'s Scope<'s>, &'s Call)>,
    ) -> Self {
        Self {
            source,
            range: function.range.clone(),
            params: params_of(source, function),
            trusts: from.is_none(),
            from,
        }
    }

    fn param(&self, name: &str) -> Option<usize> {
        let is_it = |part: &String| words(part).any(|word| word == name);
        self.params.iter().position(is_it)
    }

    /// The code that a caller hands in for `name`.
    fn handed(&self, name: &str) -> Option<(&'s Scope<'s>, Range<usize>)> {
        let n = self.param(name)?;
        let (scope, call) = self.from?;
        let own = split(scope.source, call.open + 1..call.close);
        let own = own.get(n)?.clone();
        let is_apart = self.params[n].trim_start().starts_with('{');
        let own = if is_apart {
            field_of(scope.source, own, name)?
        } else {
            own
        };
        Some((scope, own))
    }
}

fn params_of(source: &Source, function: &Function) -> Vec<String> {
    let head = function.head.start + 1..function.head.end.max(function.head.start + 2) - 1;
    let head = source.bare.get(head).unwrap_or_default();
    parts(head).into_iter().map(str::to_string).collect()
}

/// The parts of a list between brackets, by their bytes.
pub(super) fn split(source: &Source, range: Range<usize>) -> Vec<Range<usize>> {
    let mut from = range.start;
    let all = parts(&source.bare[range]).into_iter();
    all.map(|part| {
        let own = from..from + part.len();
        from = own.end + 1;
        own
    })
    .collect()
}

/// `req.rawBody` of `{ body: req.rawBody }` for `body`, and all of it when it is no object.
pub(super) fn field_of(source: &Source, range: Range<usize>, field: &str) -> Option<Range<usize>> {
    let text = &source.bare[range.clone()];
    let open = range.start + text.len() - text.trim_start().len();
    if !source.bare[open..].starts_with('{') {
        return Some(range);
    }
    let pair = source.pairs.iter().find(|p| p.open == open)?;
    let all = split(source, open + 1..pair.close);
    let mut own = all.iter().enumerate().filter_map(|(n, part)| {
        let text = &source.code[part.clone()];
        let key = text.split(':').next()?;
        let is_it = key.trim().trim_matches(['"', '\'']) == field;
        let from = part.start + if text.contains(':') { key.len() + 1 } else { 0 };
        is_it.then_some((n, from..part.end))
    });
    let (n, own) = own.next_back()?;
    // `{ hookSecret: a, ...local }` may have another one.
    let mut later = all[n + 1..].iter();
    let is_last = !later.any(|part| source.bare[part.clone()].trim_start().starts_with("..."));
    is_last.then_some(own)
}

/// What one side of a comparison is made of, when it is one of the app.
#[derive(Debug, Clone)]
pub(super) enum Own {
    /// A shared key, and whether the code asks first that it is set.
    Key { is_set: bool, is_a_text: bool },
    /// A signature over these values, named as at the place that asks for it.
    Signed(BTreeSet<String>),
}

/// Whether a piece of code has another value beside the first one, or cuts a part out.
fn is_either(bare: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"\|\||\?\?|\?[^.]|\sor\s|\sand\s|\belse\b|&&|\.(?:slice|substring|substr|subarray|charAt|at|length|size)\b|\[[^\]\n]*:[^\]\n]*\]|\[\s*-?\d";
    is_like(&FIND, look, bare)
}

/// Whether a missing value becomes a text in it: `Bearer undefined`.
fn is_put_in_a_text(code: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(
        &FIND,
        r#"\$\{|#\{|\+|\bString\s*\(|\bstr\s*\(|\bf["']|\bformat\b"#,
        code,
    )
}

/// Calls that hand on what they are given in another form.
fn is_a_form(call: &Call) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?:^|\.)(?:from|String|str|encode|toString|trim|strip|digest|hexdigest|hex|Sum|EncodeToString|bytes|b64encode|b64decode|decode|TextEncoder|Uint8Array|importKey|toLowerCase|lower|EncodeToHex|getBytes|format|join)$";
    is_like(&FIND, look, &call.chain)
}

/// Calls that make a signature or a hash.
fn makes_one(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i)(?:^|[._])(?:createHmac|hash_hmac|hmac(?:sha\d+)?)$|^hmac\.(?:new|digest)$|hmac\.(?:hexdigest|digest)$|subtle\.sign$";
    is_like(&FIND, look, chain) || is_a_hash(chain)
}

fn is_a_hash(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i)(?:^|\.)(?:createHash|md5|sha\d+(?:_\d+)?)$";
    is_like(&FIND, look, chain)
}

fn is_a_secret_name(name: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, r"(?i)secret|key|token|pass|pwd|sign|salt", name)
}

impl Checks<'_, '_> {
    /// Whether the comparison of two pieces of code says that what was sent is right. `by_sign` is
    /// `===`, for which nothing and nothing are the same.
    pub(super) fn is_a_good_pair(
        &self,
        scope: &Scope,
        (a, b): (&Range<usize>, &Range<usize>),
        by_sign: bool,
    ) -> bool {
        // Where nobody looks at the caller, a parameter may be the secret or what was sent.
        let own = [a, b].map(|side| {
            let all = values(scope.source, side, As::Value);
            let mut all = all.iter();
            let is_handed = scope.trusts && all.any(|value| scope.param(root_of(value)).is_some());
            let own = self.own(scope, side, 0);
            own.filter(|own| !(is_handed && matches!(own, Own::Key { .. })))
        });
        let (own, sent) = match own {
            [Some(own), None] => (own, b),
            [None, Some(own)] => (own, a),
            [None, None] => {
                // The caller hands in both, and is looked at by itself.
                let is_open = |side: &Range<usize>| {
                    let all = values(scope.source, side, As::Value);
                    let mut all = all.iter();
                    all.any(|value| scope.param(root_of(value)).is_some())
                };
                return scope.trusts && is_open(a) && is_open(b);
            }
            _ => return false,
        };
        // `sig || own` is right whenever nothing was sent.
        let all = self.sent(scope, sent, 0);
        if all.is_empty() || self.has_one_in_it(scope, sent, 0) {
            return false;
        }
        match own {
            Own::Key { is_set, is_a_text } => is_set || !by_sign && !is_a_text,
            Own::Signed(over) => {
                let is_right = !over.is_empty() && !over.iter().all(|one| all.contains(one));
                if is_right {
                    self.over.borrow_mut().push(over);
                }
                is_right
            }
        }
    }

    /// The same for two pieces of code as they stand in a file.
    pub(super) fn same(&self, source: &Source, a: &Range<usize>, b: &Range<usize>) -> bool {
        let scope = Scope::at(source, a.start, self.trusts);
        self.is_a_good_pair(&scope, (a, b), true)
    }

    /// Whether a call of a package compares a signature with one of the app.
    pub(super) fn is_a_good_call(&self, scope: &Scope, call: &Call) -> bool {
        let source = scope.source;
        let handed = split(source, call.open + 1..call.close);
        if !super::signatures::is_an_equal(&call.chain) {
            let at = |n: usize| handed.get(n).cloned();
            let (secret, message) = match call.last() {
                "verify" if call.chain.ends_with("subtle.verify") => (at(1), at(3)),
                "verify" => {
                    let holds = self.is_made_with_a_secret(scope, call);
                    let own = handed
                        .iter()
                        .find(|arg| self.holds(scope, arg, 0).is_some());
                    let own = own.or_else(|| handed.first().filter(|_| holds));
                    if own.is_none() {
                        return false;
                    }
                    self.over
                        .borrow_mut()
                        .push(self.sent(scope, &(call.open + 1..call.close), 0));
                    return true;
                }
                _ => (at(2), at(0)),
            };
            let (Some(secret), Some(message)) = (secret, message) else {
                return false;
            };
            let is_right = self.holds(scope, &secret, 0).is_some();
            let over = self.sent(scope, &message, 0);
            if is_right && !over.is_empty() {
                self.over.borrow_mut().push(over);
                return true;
            }
            return false;
        }
        match handed.as_slice() {
            [a, b, ..] => self.is_a_good_pair(scope, (a, b), false),
            _ => false,
        }
    }

    /// `new Webhook(process.env.HOOK_SECRET).verify(...)`, also when the object has a name.
    fn is_made_with_a_secret(&self, scope: &Scope, call: &Call) -> bool {
        let source = scope.source;
        let holds = |source: &Source, range: Range<usize>| {
            let scope = Scope::at(source, range.start, false);
            let calls = calls_in(source, &range);
            let mut calls = calls
                .iter()
                .filter(|one| one.open < call.start || one.open < range.end);
            calls.any(|one| {
                let own = split(source, one.open + 1..one.close);
                own.iter().any(|arg| self.holds(&scope, arg, 0).is_some())
            })
        };
        let object = source.bare[call.start..call.open].rfind('.').unwrap_or(0);
        if source.bare[call.start..call.start + object].contains('(') {
            return holds(source, call.start..call.start + object);
        }
        let name = root_of(&call.chain);
        let own = given(source, name, &scope.range);
        if !own.is_empty() {
            return own.into_iter().all(|one| holds(source, one.right));
        }
        let is_right = |source: &Source, one: &Given| holds(source, one.right.clone());
        scope.param(name).is_none() && self.judge.is_given_as(name, &is_right) == Some(true)
    }

    /// What `range` is when it is a signature or a key of the app on every way.
    pub(super) fn own(&self, scope: &Scope, range: &Range<usize>, depth: usize) -> Option<Own> {
        let source = scope.source;
        if depth > DEEPEST || is_either(&source.bare[range.clone()]) {
            return None;
        }
        let calls = calls_in(source, range);
        if let Some(call) = calls.iter().find(|call| makes_one(&call.chain)) {
            return self.signed(scope, range, call, depth);
        }
        if let Some((names, is_a_text)) = self.holds(scope, range, depth) {
            let mut own = names.iter();
            if !own.any(|(name, _)| is_a_secret_name(name)) {
                return None;
            }
            let mut own = names.iter();
            let is_set = own.all(|(_, is_there)| *is_there);
            return Some(Own::Key { is_set, is_a_text });
        }
        if let Some(call) = calls.iter().find(|call| !is_a_form(call)) {
            return self.given_back(scope, call, depth);
        }
        let all = values(source, range, As::Value).into_iter();
        let mut all = all.filter_map(|value| self.own_name(scope, root_of(&value), depth));
        all.next()
    }

    fn own_name(&self, scope: &Scope, name: &str, depth: usize) -> Option<Own> {
        if let Some((scope, range)) = scope.handed(name) {
            return self.own(scope, &range, depth + 1);
        }
        let mut own = given(scope.source, name, &scope.range);
        // `h.update(body)` makes the signature go on.
        own.retain(|one| !scope.source.bare[..one.at].ends_with(".update"));
        let own: Option<Vec<Own>> = own
            .iter()
            .map(|one| self.own(scope, &one.right, depth + 1))
            .collect();
        own.and_then(|own| own.into_iter().next_back())
    }

    /// What a function of the repositories gives back, on every way.
    fn given_back(&self, scope: &Scope, call: &Call, depth: usize) -> Option<Own> {
        let name = super::suppliers::last_name(&call.chain);
        let all = self.judge.suppliers.definitions(name);
        let each: Option<Vec<Own>> = all
            .iter()
            .map(|one| {
                let source = self.judge.source(&one.path)?;
                let own = source.functions.iter().filter(|f| {
                    f.name.as_deref() == Some(name)
                        && (one.from..=one.to).contains(&source.line(f.range.start))
                });
                let function = own.min_by_key(|f| f.range.start)?;
                let inner = Scope::of(&source, function, Some((scope, call)));
                let each = super::signatures::gives_back(&source, function).into_iter();
                let each: Option<Vec<Own>> = each
                    .map(|given| self.own(&inner, &given, depth + 1))
                    .collect();
                each?.into_iter().next_back()
            })
            .collect();
        each?.into_iter().next_back()
    }

    /// The signature that `call` makes, when it has a secret and something it is made over.
    fn signed(
        &self,
        scope: &Scope,
        range: &Range<usize>,
        call: &Call,
        depth: usize,
    ) -> Option<Own> {
        let source = scope.source;
        const PUTS: &[&str] = &["update", "Update", "write", "Write", "WriteString"];
        let mut handed = split(source, call.open + 1..call.close);
        let is_named = call.last().eq_ignore_ascii_case("createHmac");
        let secret = if is_named {
            Some(handed.get(1)?.clone())
        } else {
            None
        };
        // `h.update(body)` stands by itself when the signature has a name.
        for one in calls_in(source, &scope.range) {
            let is_in_it = || {
                let root = root_of(&one.chain);
                let all = given(source, root, &scope.range);
                let mut all = all.iter();
                all.any(|given| given.right.contains(&call.start))
            };
            let is_here = range.contains(&one.open) && one.open > call.open;
            if PUTS.contains(&one.last()) && (is_here || !one.chain.starts_with('.') && is_in_it())
            {
                handed.extend(split(source, one.open + 1..one.close));
            }
        }
        let is_one = |arg: &Range<usize>| self.holds(scope, arg, depth).is_some();
        let secret = match secret {
            Some(secret) => Some(secret).filter(is_one),
            None => handed.iter().find(|arg| is_one(arg)).cloned(),
        }?;
        let mut over = BTreeSet::new();
        for arg in handed {
            if arg != secret || is_a_hash(&call.chain) {
                over.extend(self.sent(scope, &arg, depth));
            }
        }
        Some(Own::Signed(over))
    }

    /// The settings that `range` holds when it is a secret on every way, each with whether reading it
    /// throws when nothing is there, and whether they are put into a text.
    pub(super) fn holds(
        &self,
        scope: &Scope,
        range: &Range<usize>,
        depth: usize,
    ) -> Option<(Vec<(String, bool)>, bool)> {
        let source = scope.source;
        let code = &source.code[range.clone()];
        if depth > DEEPEST || is_either(&source.bare[range.clone()]) {
            return None;
        }
        let by_name = read_by_name(code);
        let calls = calls_in(source, range);
        if by_name.is_empty() && calls.iter().any(|call| !is_a_form(call)) {
            return None;
        }
        let mut found = Vec::new();
        let mut is_a_text = is_put_in_a_text(code);
        for (name, throws) in by_name {
            if self.judge.has_a_default(&name) {
                return None;
            }
            let is_there = throws || self.is_there(source, &name, range.start);
            found.push((name, is_there));
        }
        if found.is_empty() {
            for value in values(source, range, As::Value) {
                if let Some((names, is_text)) = self.secret(scope, &value, range.start, depth) {
                    found.extend(names);
                    is_a_text |= is_text;
                }
            }
        }
        // A missing one that is put into a text is a text that everybody knows.
        if is_a_text && !found.iter().all(|(_, is_there)| *is_there) {
            return None;
        }
        let is_public = found.iter().any(|(name, _)| is_a_public_key(name));
        (!found.is_empty() && !is_public).then_some((found, is_a_text))
    }

    /// Whether nobody comes to `at` when a setting isn't there.
    fn is_there(&self, source: &Source, name: &str, at: usize) -> bool {
        is_asked_before(source, name, at) || self.judge.is_asked_at_the_start(name, source)
    }

    /// The same for one value. `if (!key) return` in front of it asks for all that is behind it.
    fn secret(
        &self,
        scope: &Scope,
        value: &str,
        at: usize,
        depth: usize,
    ) -> Option<(Vec<(String, bool)>, bool)> {
        let (mut names, is_a_text) = self.secret_behind(scope, value, at, depth)?;
        if !value.contains('.') && is_asked_before(scope.source, value, at) {
            names.iter_mut().for_each(|(_, is_there)| *is_there = true);
        }
        Some((names, is_a_text))
    }

    fn secret_behind(
        &self,
        scope: &Scope,
        value: &str,
        at: usize,
        depth: usize,
    ) -> Option<(Vec<(String, bool)>, bool)> {
        let source = scope.source;
        let root = root_of(value);
        let last = value.rsplit('.').next().unwrap_or(value);
        let setting = |name: &str| {
            let is_right = !self.judge.has_a_default(name);
            is_right.then(|| {
                let is_there = self.is_there(source, name, at);
                (vec![(name.to_string(), is_there)], false)
            })
        };
        if let Some(env) = SETTINGS.iter().find(|env| covers(env, value)) {
            return if value.len() > env.len() {
                setting(last)
            } else {
                None
            };
        }
        if let Some((scope, range)) = scope.handed(root) {
            return self.holds(scope, &range, depth + 1);
        }
        if scope.param(root).is_some() {
            // `secret = 'dev'` when nobody hands one in.
            let has_none = scope.from.is_none() && scope.trusts;
            return has_none.then(|| (vec![(root.to_string(), true)], false));
        }
        if is_a_setting(root) {
            // `env` of a framework is read as it is, and one of the app has to be found.
            static OF_A_PACKAGE: OnceLock<Option<Regex>> = OnceLock::new();
            let look = r#"from\s+["'](?:\$env/|cloudflare:)"#;
            let is_right = is_known(source, value, at)
                && (is_like(&OF_A_PACKAGE, look, &source.code) || self.judge.is_shown(last));
            return is_right.then(|| setting(last)).flatten();
        }
        let of = |source: &Source, scope: &Scope, one: &Given| {
            // `const { HOOK_SECRET } = process.env`
            let right = source.bare[one.right.clone()].trim().trim_end_matches(';');
            if SETTINGS.contains(&right.trim_end()) {
                return setting(root);
            }
            let range = field_of(source, one.right.clone(), last)?;
            self.holds(scope, &range, depth + 1)
        };
        let own = given(source, root, &scope.range);
        if !own.is_empty() {
            let own = own.iter().map(|one| of(source, scope, one));
            let own: Option<Vec<_>> = own.collect();
            return own?.into_iter().next_back();
        }
        let is_elsewhere = is_loud(root) || is_known(source, root, at);
        let found = std::cell::RefCell::new(None);
        let is_right = |source: &Source, one: &Given| {
            let own = of(source, &Scope::at(source, one.at, false), one);
            let is_one = own.is_some();
            *found.borrow_mut() = own;
            is_one
        };
        let is_all = self.judge.is_given_as(root, &is_right) == Some(true);
        let is_here = given(source, root, &(0..source.bare.len()));
        (is_all && (is_elsewhere || !is_here.is_empty()))
            .then(|| found.into_inner())
            .flatten()
    }

    /// The values behind `range` that come from outside, named as at the place that asks: `body` in a
    /// function that is handed `req.rawBody` is `req.rawBody`.
    pub(super) fn sent(
        &self,
        scope: &Scope,
        range: &Range<usize>,
        depth: usize,
    ) -> BTreeSet<String> {
        let source = scope.source;
        let mut found = BTreeSet::new();
        if depth > DEEPEST {
            return found;
        }
        // `await readRawBody(event)`
        for call in calls_in(source, range) {
            let name = call.last();
            if !is_a_form(&call) && !makes_one(&call.chain) && is_a_message(name) {
                found.insert(call.chain.trim_start_matches('.').to_string());
            }
        }
        for value in values(source, range, As::Value) {
            found.extend(self.sent_name(scope, &value, depth));
        }
        found
    }

    fn sent_name(&self, scope: &Scope, value: &str, depth: usize) -> BTreeSet<String> {
        static TOOL: OnceLock<Option<Regex>> = OnceLock::new();
        let source = scope.source;
        let root = root_of(value);
        let rest = &value[root.len()..];
        // `hashlib.sha256` and `crypto` are no values.
        let tool = r"^(?:hashlib|crypto|CryptoJS|Buffer|sha\d+|hmac|OpenSSL|Digest|enc|encoder|console|JSON|String)(?:\.|$)";
        if is_like(&TOOL, tool, value) || super::origin::is_fixed(value) {
            return BTreeSet::new();
        }
        let more = |all: BTreeSet<String>, rest: &str| -> BTreeSet<String> {
            all.into_iter().map(|one| format!("{one}{rest}")).collect()
        };
        if let Some((outer, range)) = scope.handed(root) {
            return more(self.sent(outer, &range, depth + 1), rest);
        }
        let all = given(source, root, &scope.range);
        if scope.param(root).is_some() || all.is_empty() {
            return BTreeSet::from([value.to_string()]);
        }
        let mut found = BTreeSet::new();
        for one in all {
            // `const { body } = req` is `req.body`.
            let left = source.bare[one.at..one.right.start].trim_end_matches(['=', ' ']);
            let is_apart = left.ends_with('}') || source.bare[one.at..].starts_with('{');
            let field = if is_apart {
                format!(".{root}{rest}")
            } else {
                rest.to_string()
            };
            found.extend(more(self.sent(scope, &one.right, depth + 1), &field));
        }
        found
    }

    /// Whether some way behind `range` is a signature or a key of the app.
    fn has_one_in_it(&self, scope: &Scope, range: &Range<usize>, depth: usize) -> bool {
        let source = scope.source;
        if depth > DEEPEST {
            return true;
        }
        let calls = calls_in(source, range);
        if calls.iter().any(|call| makes_one(&call.chain))
            || !read_by_name(&source.code[range.clone()]).is_empty()
        {
            return true;
        }
        values(source, range, As::Value).iter().any(|value| {
            if SETTINGS.iter().any(|env| covers(env, value)) {
                return true;
            }
            if let Some((scope, range)) = scope.handed(root_of(value)) {
                return self.has_one_in_it(scope, &range, depth + 1);
            }
            let all = given(source, root_of(value), &scope.range);
            all.iter()
                .any(|one| self.has_one_in_it(scope, &one.right, depth + 1))
        })
    }

    /// Whether a call of a package throws for a wrong signature and has a secret of the app.
    pub(super) fn throws_by_itself(&self, scope: &Scope, call: &Call) -> bool {
        throws_for_a_signature(&call.chain) && self.is_a_good_call(scope, call)
    }
}
