//! What the code shows about one option of a call, for both languages: set to a value, not
//! there, or not shown with the reason. Shared by the rules that read options from the AI map's
//! calls: the limits (#382) and the dangerous agent switches (#372).
//!
//! An option is found where a reader of the code would look for it: in the options object at the
//! call, in a Python keyword, in a constant object the call names or spreads, and in a settings
//! class called with keywords. The last value wins, as in the languages themselves. A spread or
//! a key the code computes after the value, a write into the object later in the file and a
//! function the object is handed to can each change it, so the option is then not shown.
//!
//! [`Reader::number`] then says what a value in a numeric position is: a limit, no limit, or
//! open. It never returns the client's own text: a reason names plain names only
//! ([`names::shown`]), so a key pasted next to an option never reaches the map.
//!
//! The work is counted ([`Reader::steps`]) and each object is read once per key, so constants
//! that spread each other do not multiply it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;

use tree_sitter::Node;

use crate::ai_app::extractors::tools_and_stores::names::{self, Bound, Names, Resolved};
use crate::ai_app::extractors::tools_and_stores::syntax::{self, Arg, Member, Syntax};
use crate::ai_app::inventory::{LineRef, RepoPath};
use crate::extract::ecma_walk::named_children;
use crate::model_calls::table::SdkLang;

/// How far a value is followed through names that hold names.
const MAX_HOPS: usize = 8;

/// How deep objects may spread each other before the reader stops, so a very long chain in the
/// client's code never runs out of stack.
const MAX_DEPTH: usize = 64;

/// What the code shows about one option.
#[derive(Debug, Clone)]
pub(crate) enum Shown<'t> {
    /// Set to this value.
    Value(Node<'t>),
    /// The code shows it is not set.
    Absent,
    /// The code does not settle it, with the reason in plain words.
    Hidden(String),
}

/// What a value in the place of a limit is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Number {
    /// A limit: a number, or a setting the code reads.
    Limit,
    /// No limit: `null`, `undefined`, `None`, infinity or a number that means none.
    Off,
    /// The code does not settle it, with the reason.
    Open(String),
}

/// Reads the options of the calls in one file.
pub(crate) struct Reader<'a, 't, S> {
    pub(crate) names: &'a Names<'t>,
    pub(crate) source: &'t str,
    pub(crate) file: RepoPath,
    /// Each object read once per key. `None` while it is being read, which ends a circle.
    memo: RefCell<HashMap<(usize, String), Option<Shown<'t>>>>,
    /// The uses of a declaration that can change one of its keys, found once per key.
    changers: RefCell<HashMap<(usize, String), Vec<usize>>>,
    steps: Cell<usize>,
    /// How many objects are being read inside each other now.
    depth: Cell<usize>,
    syntax: PhantomData<S>,
}

const CIRCLE: &str = "it is built from values that refer to each other";
const COMPUTED: &str = "the code works it out when it runs";

impl<'a, 't, S: Syntax> Reader<'a, 't, S> {
    pub(crate) fn new(names: &'a Names<'t>, source: &'t str, file: RepoPath) -> Self {
        Reader {
            names,
            source,
            file,
            memo: RefCell::new(HashMap::new()),
            changers: RefCell::new(HashMap::new()),
            steps: Cell::new(0),
            depth: Cell::new(0),
            syntax: PhantomData,
        }
    }

    /// The nodes and values looked at so far.
    pub(crate) fn steps(&self) -> usize {
        self.steps.get()
    }

    pub(crate) fn step(&self, count: usize) {
        self.steps.set(self.steps.get().saturating_add(count));
    }

    pub(crate) fn text(&self, node: Node<'_>) -> &'t str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    /// A node's text with white space dropped (`Promise\n  .race`).
    pub(crate) fn compact(&self, node: Node<'_>) -> String {
        self.text(node).split_whitespace().collect()
    }

    pub(crate) fn at(&self, node: Node<'_>) -> LineRef {
        LineRef {
            file: self.file.clone(),
            line: syntax::line(node),
        }
    }

    /// The last name of a call's callee: `create` of `client.chat.completions.create(..)`.
    pub(crate) fn callee_name(&self, call: Node<'t>) -> String {
        let Some(callee) = S::callee(call).map(S::inner) else {
            return String::new();
        };
        match S::member_parts(callee, self.source) {
            Some((_, name)) => name.to_string(),
            None if S::is_identifier(callee) => self.text(callee).to_string(),
            None => String::new(),
        }
    }

    /// The positional argument at `index`, or why it is not shown.
    pub(crate) fn positional(&self, call: Node<'t>, index: usize) -> Shown<'t> {
        let mut position = 0;
        for arg in S::args(call, self.source) {
            match arg {
                Arg::Positional(node) if position == index => return Shown::Value(node),
                Arg::Positional(_) => position += 1,
                Arg::Splat if S::LANG == SdkLang::Ecma => {
                    return Shown::Hidden("the arguments are built in another place".to_string())
                }
                Arg::Splat | Arg::Keyword(..) => {}
            }
        }
        Shown::Absent
    }

    /// The option at `path` of a call: in JavaScript inside the options object at `index`, in
    /// Python a keyword.
    pub(crate) fn option(&self, call: Node<'t>, index: usize, path: &[&str]) -> Shown<'t> {
        if S::LANG == SdkLang::Python {
            let Some((first, rest)) = path.split_first() else {
                return Shown::Absent;
            };
            return match self.keyword(call, first) {
                Shown::Value(value) if !rest.is_empty() => self.path(value, rest),
                other => other,
            };
        }
        match self.positional(call, index) {
            Shown::Value(options) => self.path(options, path),
            other => other,
        }
    }

    /// The value at `path` inside an object.
    pub(crate) fn path(&self, object: Node<'t>, path: &[&str]) -> Shown<'t> {
        let mut current = object;
        for key in path {
            match self.key(current, key) {
                Shown::Value(value) => current = value,
                other => return other,
            }
        }
        Shown::Value(current)
    }

    /// The value under `key` of an object: a literal, a name that holds one or a settings class
    /// called with keywords.
    pub(crate) fn key(&self, object: Node<'t>, key: &str) -> Shown<'t> {
        let object = S::inner(object);
        let slot = (object.id(), key.to_string());
        if let Some(known) = self.memo.borrow().get(&slot) {
            return known
                .clone()
                .unwrap_or_else(|| Shown::Hidden(CIRCLE.to_string()));
        }
        if self.depth.get() >= MAX_DEPTH {
            return Shown::Hidden("the options are built through too many steps".to_string());
        }
        self.memo.borrow_mut().insert(slot.clone(), None);
        self.depth.set(self.depth.get() + 1);
        let found = self.read_key(object, key);
        self.depth.set(self.depth.get() - 1);
        self.memo.borrow_mut().insert(slot, Some(found.clone()));
        found
    }

    fn read_key(&self, object: Node<'t>, key: &str) -> Shown<'t> {
        self.step(1);
        if is_nothing(object, self.source) {
            return Shown::Absent;
        }
        if S::is_object(object) {
            return self.member(object, key);
        }
        if S::is_identifier(object) {
            return self.key_of_name(object, key);
        }
        // `Object.freeze({ .. })` is the object itself.
        if S::is_call(object)
            && S::callee(object).is_some_and(|c| {
                matches!(self.compact(c).as_str(), "Object.freeze" | "Object.seal")
            })
        {
            if let Shown::Value(inner) = self.positional(object, 0) {
                return self.key(inner, key);
            }
        }
        if S::LANG == SdkLang::Python && S::is_call(object) {
            let class = self.callee_name(object);
            if class == "dict" || class.starts_with(|c: char| c.is_ascii_uppercase()) {
                return self.keyword(object, key);
            }
        }
        Shown::Hidden("the options are built in another place".to_string())
    }

    fn key_of_name(&self, name: Node<'t>, key: &str) -> Shown<'t> {
        let text = self.text(name);
        let shown = names::shown(text);
        match self.names.resolve(text, name.start_byte()) {
            Resolved::One(index) => match &self.names.decl(index).bound {
                Bound::Value(value) => {
                    if self.changed_later(index, name, key) {
                        return Shown::Hidden(format!(
                            "{shown} can be changed after it is made, so what it holds at the \
                             call is not settled"
                        ));
                    }
                    self.key(*value, key)
                }
                Bound::Param => Shown::Hidden(format!(
                    "the options are {shown}, which the caller passes in"
                )),
                Bound::Import { .. } => Shown::Hidden(format!(
                    "the options are {shown}, which is made in another file"
                )),
                _ => Shown::Hidden(format!("what {shown} holds is not settled by the code")),
            },
            Resolved::Several => Shown::Hidden(format!(
                "{shown} is given a value more than once, so what it holds at the call is not \
                 settled"
            )),
            Resolved::Free => Shown::Hidden(format!("{shown} is not made in this file")),
        }
    }

    /// The last member that sets `key`; a spread or a computed key after it can replace it.
    fn member(&self, object: Node<'t>, key: &str) -> Shown<'t> {
        let mut found = Shown::Absent;
        for member in S::members(object, self.source) {
            self.step(1);
            match member {
                Member::Pair { key: k, value, .. } if k == key => found = Shown::Value(value),
                Member::Pair { .. } => {}
                Member::Spread(other) => match self.key(other, key) {
                    Shown::Absent => {}
                    other => found = other,
                },
                Member::Other(node) => {
                    if may_name_any_key(node) {
                        found = Shown::Hidden(
                            "a key of the options is one the code works out when it runs"
                                .to_string(),
                        );
                    }
                }
            }
        }
        found
    }

    /// Python: the keyword `key` of a call, through `**settings`.
    pub(crate) fn keyword(&self, call: Node<'t>, key: &str) -> Shown<'t> {
        let mut found = Shown::Absent;
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return found;
        };
        for arg in named_children(arguments) {
            self.step(1);
            match arg.kind() {
                "keyword_argument" => {
                    let named = arg
                        .child_by_field_name("name")
                        .is_some_and(|n| self.text(n) == key);
                    if let (true, Some(value)) = (named, arg.child_by_field_name("value")) {
                        // A keyword written at the call cannot be given again by a `**`.
                        return Shown::Value(value);
                    }
                }
                "dictionary_splat" => {
                    if let Some(inner) = named_children(arg).into_iter().next() {
                        match self.key(inner, key) {
                            Shown::Absent => {}
                            other => found = other,
                        }
                    }
                }
                _ => {}
            }
        }
        found
    }

    /// Whether the file can change `key` of the object a name holds after it is made: a write
    /// into the key, a method that writes keys, or a call the object is handed to. `at` is the
    /// use being read, which is a call that reads it.
    fn changed_later(&self, decl: usize, at: Node<'t>, key: &str) -> bool {
        let slot = (decl, key.to_string());
        let mut changers = self.changers.borrow_mut();
        let found = changers.entry(slot).or_insert_with(|| {
            self.names
                .uses(decl)
                .iter()
                .filter(|n| self.can_change(**n, key))
                .map(|n| n.id())
                .collect()
        });
        found.iter().any(|id| *id != at.id())
    }

    /// Whether `node`, a use of a name that holds an object, can change the object's `key`.
    fn can_change(&self, node: Node<'t>, key: &str) -> bool {
        /// Calls that read an object and never write into it.
        const READERS: &[&str] = &[
            "stringify",
            "dumps",
            "log",
            "info",
            "debug",
            "warn",
            "warning",
            "error",
            "print",
            "create",
            "stream",
            "parse",
            "complete",
            "generateContent",
            "generateContentStream",
            "generate_content",
            "generate_content_stream",
            "generateText",
            "streamText",
            "generateObject",
            "streamObject",
            "post",
            "fetch",
            "request",
            "len",
            "keys",
            "entries",
            "freeze",
            "toolRunner",
            "tool_runner",
            "runTools",
        ];
        const WRITERS: &[&str] = &["update", "setdefault", "pop", "clear", "popitem"];
        self.step(1);
        if let Some((member, name)) = S::member_of(node, self.source) {
            if WRITERS.contains(&name) && S::call_of(member).is_some() {
                return true;
            }
            return is_written(member) && name == key;
        }
        let Some(parent) = S::outer(node).parent() else {
            return false;
        };
        match parent.kind() {
            "subscript" | "subscript_expression" => {
                let index = parent
                    .child_by_field_name("subscript")
                    .or_else(|| parent.child_by_field_name("index"));
                let other_key = index
                    .and_then(|i| S::string(i, self.source))
                    .is_some_and(|k| k != key);
                is_written(parent) && !other_key
            }
            "arguments" | "argument_list" => parent
                .parent()
                .is_some_and(|call| !READERS.contains(&self.callee_name(call).as_str())),
            _ => false,
        }
    }

    /// What `value` is in the place of a limit. `zero_is_none`: the library reads zero as no
    /// limit.
    pub(crate) fn number(&self, value: Node<'t>, zero_is_none: bool) -> Number {
        self.number_at(value, zero_is_none, 0)
    }

    fn number_at(&self, value: Node<'t>, zero_is_none: bool, hops: usize) -> Number {
        self.step(1);
        if hops > MAX_HOPS {
            return Number::Open(CIRCLE.to_string());
        }
        let next = |node: Node<'t>| self.number_at(node, zero_is_none, hops + 1);
        let value = S::inner(value);
        if is_nothing(value, self.source) || value.kind() == "false" {
            return Number::Off;
        }
        match value.kind() {
            "number" | "integer" | "float" => self.literal(value, zero_is_none),
            "unary_expression" | "unary_operator" => {
                let text = self.compact(value);
                let of = value.child_by_field_name("argument");
                match (text.chars().next(), of) {
                    // `-1` is how some libraries spell "no limit".
                    (Some('-'), _) => Number::Off,
                    // `+process.env.LIMIT` makes a number of a setting.
                    (Some('+'), Some(of)) => self.converted(of, zero_is_none, hops),
                    _ => Number::Open(COMPUTED.to_string()),
                }
            }
            "identifier" | "shorthand_property_identifier" => self.name(value, zero_is_none, hops),
            "member_expression" | "subscript_expression" | "attribute" | "subscript" => {
                self.setting(value, zero_is_none, hops)
            }
            "binary_expression" | "binary_operator" | "boolean_operator" => {
                let operator = value
                    .child_by_field_name("operator")
                    .map(|o| self.text(o))
                    .unwrap_or_default();
                let (Some(left), Some(right)) = (
                    value.child_by_field_name("left"),
                    value.child_by_field_name("right"),
                ) else {
                    return Number::Open(COMPUTED.to_string());
                };
                match operator {
                    // `settings.max ?? 500`: the right side is what holds when the left is empty.
                    "??" | "||" | "or" => match next(right) {
                        Number::Limit => Number::Limit,
                        _ => Number::Open("it is only set in some cases".to_string()),
                    },
                    "+" | "-" | "*" | "/" | "//" | "%" | "**" => match (next(left), next(right)) {
                        (Number::Limit, Number::Limit) => Number::Limit,
                        (Number::Open(why), _) | (_, Number::Open(why)) => Number::Open(why),
                        _ => Number::Open(COMPUTED.to_string()),
                    },
                    _ => Number::Open(COMPUTED.to_string()),
                }
            }
            "ternary_expression" | "conditional_expression" => {
                let branches = self.branches(value);
                let answers: Vec<Number> = branches.into_iter().map(next).collect();
                if !answers.is_empty() && answers.iter().all(|a| *a == Number::Limit) {
                    Number::Limit
                } else {
                    Number::Open("it is only set in some cases".to_string())
                }
            }
            // Python: `timeout=(3, 27)`, one number for the connection and one for the answer.
            "tuple" => {
                let parts = named_children(value);
                if !parts.is_empty() && parts.iter().all(|p| next(*p) == Number::Limit) {
                    Number::Limit
                } else {
                    Number::Open("only a part of it is set".to_string())
                }
            }
            "call_expression" | "call" | "new_expression" => self.called(value, zero_is_none, hops),
            _ => Number::Open(COMPUTED.to_string()),
        }
    }

    /// The result branches of a conditional value.
    pub(crate) fn branches(&self, value: Node<'t>) -> Vec<Node<'t>> {
        if value.kind() == "ternary_expression" {
            return ["consequence", "alternative"]
                .iter()
                .filter_map(|f| value.child_by_field_name(f))
                .collect();
        }
        // Python: `a if test else b` is three children, the test in the middle.
        match named_children(value).as_slice() {
            [first, _, last] => vec![*first, *last],
            _ => Vec::new(),
        }
    }

    fn literal(&self, value: Node<'t>, zero_is_none: bool) -> Number {
        let digits: String = self.text(value).chars().filter(|c| *c != '_').collect();
        let zero = digits.parse::<f64>().is_ok_and(|n| n == 0.0);
        match (zero, zero_is_none) {
            (false, _) => Number::Limit,
            (true, true) => Number::Off,
            (true, false) => Number::Open("it is zero".to_string()),
        }
    }

    fn name(&self, name: Node<'t>, zero_is_none: bool, hops: usize) -> Number {
        let text = self.text(name);
        if text == "Infinity" {
            return Number::Off;
        }
        let shown = names::shown(text);
        match self.names.resolve(text, name.start_byte()) {
            Resolved::One(index) => {
                let decl = self.names.decl(index);
                match &decl.bound {
                    Bound::Value(value) => self.number_at(*value, zero_is_none, hops + 1),
                    Bound::Import { .. } => Number::Limit,
                    Bound::Param => {
                        let default = parameter_default(decl.at)
                            .map(|d| self.number_at(d, zero_is_none, hops + 1));
                        match default {
                            Some(Number::Limit) => Number::Limit,
                            _ => Number::Open(format!("it is {shown}, which the caller passes in")),
                        }
                    }
                    _ => Number::Open(format!("what {shown} holds is not settled by the code")),
                }
            }
            Resolved::Several => Number::Open(format!("{shown} is given a value more than once")),
            Resolved::Free => Number::Open(format!("{shown} is not made in this file")),
        }
    }

    /// `process.env.MAX`, `settings.max_answer`, `LIMITS["answer"]`: a setting the code reads,
    /// unless it hangs on something a caller passes in.
    fn setting(&self, value: Node<'t>, zero_is_none: bool, hops: usize) -> Number {
        if self.reads_environment(value) {
            return Number::Limit;
        }
        if self.compact(value).ends_with("POSITIVE_INFINITY")
            || self.compact(value).ends_with("math.inf")
        {
            return Number::Off;
        }
        let (base, path) = self.base_of(value);
        if self.is_self(base) {
            let [Some(field)] = path.as_slice() else {
                return Number::Open(
                    "it is held in an object whose value is not shown".to_string(),
                );
            };
            return match self.field_values(base, field).as_slice() {
                [only] => self.number_at(*only, zero_is_none, hops + 1),
                _ => Number::Open(format!(
                    "it is {} of the object, which the class does not set once",
                    names::shown(field)
                )),
            };
        }
        if !S::is_identifier(base) {
            return Number::Open("it is held in an object whose value is not shown".to_string());
        }
        let text = self.text(base);
        let shown = names::shown(text);
        match self.names.resolve(text, base.start_byte()) {
            Resolved::One(index) => match &self.names.decl(index).bound {
                Bound::Import { .. } | Bound::Class(_) => Number::Limit,
                Bound::Param => Number::Open(format!(
                    "it is read from {shown}, which the caller passes in"
                )),
                Bound::Value(held) if S::is_object(*held) => {
                    let keys: Option<Vec<&str>> = path.iter().map(|p| p.as_deref()).collect();
                    match keys.map(|k| self.path(base, &k)) {
                        Some(Shown::Value(found)) => self.number_at(found, zero_is_none, hops + 1),
                        Some(Shown::Hidden(why)) => Number::Open(why),
                        Some(Shown::Absent) => {
                            Number::Open(format!("{shown} is not shown to hold it"))
                        }
                        None => Number::Open(COMPUTED.to_string()),
                    }
                }
                // `const settings = loadSettings()`: a setting, unless a caller's value is in it.
                Bound::Value(held)
                    if S::is_call(S::inner(*held)) && !self.uses_a_parameter(*held) =>
                {
                    Number::Limit
                }
                _ => Number::Open(format!("what {shown} holds is not settled by the code")),
            },
            Resolved::Several => Number::Open(format!("{shown} is given a value more than once")),
            Resolved::Free => Number::Open(format!("{shown} is not made in this file")),
        }
    }

    /// `this` or `self`.
    pub(crate) fn is_self(&self, node: Node<'_>) -> bool {
        node.kind() == "this" || (node.kind() == "identifier" && self.text(node) == "self")
    }

    /// The values the class around `at` gives `this.name` or `self.name`, `null` left out: a
    /// field with a value, and each assignment.
    pub(crate) fn field_values(&self, at: Node<'t>, name: &str) -> Vec<Node<'t>> {
        let mut class = at.parent();
        while let Some(n) = class {
            if matches!(
                n.kind(),
                "class_declaration" | "class" | "abstract_class_declaration" | "class_definition"
            ) {
                break;
            }
            class = n.parent();
        }
        let Some(class) = class else {
            return Vec::new();
        };
        let mut values = Vec::new();
        for node in crate::extract::ecma_walk::descendants(class) {
            self.step(1);
            let value = match node.kind() {
                "public_field_definition" | "field_definition" => node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("property"))
                    .filter(|n| self.text(*n) == name)
                    .and_then(|_| node.child_by_field_name("value")),
                "assignment_expression" | "assignment" => node
                    .child_by_field_name("left")
                    .and_then(|l| S::member_parts(l, self.source))
                    .filter(|(object, prop)| *prop == name && self.is_self(*object))
                    .and_then(|_| node.child_by_field_name("right")),
                _ => None,
            };
            values.extend(value.filter(|v| !is_nothing(S::inner(*v), self.source)));
        }
        values
    }

    fn uses_a_parameter(&self, value: Node<'t>) -> bool {
        crate::extract::ecma_walk::descendants(value)
            .into_iter()
            .any(|n| {
                self.step(1);
                S::is_identifier(n)
                    && match self.names.resolve(self.text(n), n.start_byte()) {
                        Resolved::One(i) => matches!(self.names.decl(i).bound, Bound::Param),
                        _ => false,
                    }
            })
    }

    /// The name a chain of members starts from, with the keys after it (`None`: a key the code
    /// works out).
    pub(crate) fn base_of(&self, value: Node<'t>) -> (Node<'t>, Vec<Option<String>>) {
        let mut keys = Vec::new();
        let mut current = S::inner(value);
        loop {
            if let Some((object, name)) = S::member_parts(current, self.source) {
                keys.push(Some(name.to_string()));
                current = S::inner(object);
                continue;
            }
            let (object, index) = match current.kind() {
                "subscript_expression" => (
                    current.child_by_field_name("object"),
                    current.child_by_field_name("index"),
                ),
                "subscript" => (
                    current.child_by_field_name("value"),
                    current.child_by_field_name("subscript"),
                ),
                _ => break,
            };
            let (Some(object), Some(index)) = (object, index) else {
                break;
            };
            keys.push(S::string(index, self.source));
            current = S::inner(object);
        }
        keys.reverse();
        (current, keys)
    }

    fn reads_environment(&self, value: Node<'t>) -> bool {
        const PLACES: &[&str] = &[
            "process.env",
            "import.meta.env",
            "Bun.env",
            "os.environ",
            "environ[",
        ];
        let text = self.compact(value);
        PLACES.iter().any(|p| text.starts_with(p))
    }

    fn called(&self, call: Node<'t>, zero_is_none: bool, hops: usize) -> Number {
        let callee = S::callee(call).map(|c| self.compact(c)).unwrap_or_default();
        let last = self.callee_name(call);
        let args: Vec<Node<'t>> = S::args(call, self.source)
            .into_iter()
            .filter_map(|a| match a {
                Arg::Positional(n) | Arg::Keyword(_, n) => Some(n),
                Arg::Splat => None,
            })
            .collect();
        let next = |node: Node<'t>| self.number_at(node, zero_is_none, hops + 1);
        if matches!(
            callee.as_str(),
            "Deno.env.get" | "os.getenv" | "getenv" | "os.environ.get" | "environ.get"
        ) {
            // The default, when there is one, is what holds with no setting.
            return match args
                .get(1)
                .map(|d| S::string(*d, self.source).map_or_else(|| next(*d), |_| Number::Limit))
            {
                None | Some(Number::Limit) => Number::Limit,
                Some(_) => Number::Open("it is only set in some cases".to_string()),
            };
        }
        match last.as_str() {
            "Number" | "parseInt" | "parseFloat" | "int" | "float" | "floor" | "round" | "ceil"
            | "trunc" => match args.first() {
                Some(arg) => match S::string(*arg, self.source) {
                    Some(text) if text.trim().trim_start_matches('+').starts_with("inf") => {
                        Number::Off
                    }
                    Some(_) => Number::Limit,
                    None => self.converted(*arg, zero_is_none, hops),
                },
                None => Number::Open(COMPUTED.to_string()),
            },
            "min" if args.iter().any(|a| next(*a) == Number::Limit) => Number::Limit,
            "max" if !args.is_empty() && args.iter().all(|a| next(*a) == Number::Limit) => {
                Number::Limit
            }
            // `httpx.Timeout(60.0, read=5.0)`, `aiohttp.ClientTimeout(total=60)`,
            // `timedelta(seconds=60)`.
            "Timeout" | "ClientTimeout" | "timedelta" => {
                let answers: Vec<Number> = args.iter().map(|a| next(*a)).collect();
                if answers.contains(&Number::Limit) {
                    Number::Limit
                } else if !answers.is_empty() && answers.iter().all(|a| *a == Number::Off) {
                    Number::Off
                } else {
                    Number::Open(COMPUTED.to_string())
                }
            }
            _ => Number::Open(COMPUTED.to_string()),
        }
    }

    /// The argument of `Number(..)` or `int(..)`: `process.env.MAX ?? "800"` is a setting with
    /// a default written as text.
    fn converted(&self, arg: Node<'t>, zero_is_none: bool, hops: usize) -> Number {
        let inner = S::inner(arg);
        let default = matches!(inner.kind(), "binary_expression" | "boolean_operator")
            .then(|| inner.child_by_field_name("right"))
            .flatten()
            .filter(|right| S::string(*right, self.source).is_some());
        if default.is_some() {
            return Number::Limit;
        }
        self.number_at(arg, zero_is_none, hops + 1)
    }
}

/// `null`, `undefined` or `None`.
pub(crate) fn is_nothing(node: Node<'_>, source: &str) -> bool {
    matches!(node.kind(), "null" | "undefined" | "none")
        || (node.kind() == "identifier" && syntax::text(node, source) == "undefined")
}

/// Whether a member whose key the reader does not know may name any key. A method with a plain
/// name and a dictionary key that is a number name one key, which is not an option.
fn may_name_any_key(member: Node<'_>) -> bool {
    let key = member
        .child_by_field_name("key")
        .or_else(|| member.child_by_field_name("name"));
    match key {
        Some(key) => !matches!(
            key.kind(),
            "property_identifier" | "number" | "integer" | "float" | "true" | "false" | "none"
        ),
        None => member.kind() != "comment",
    }
}

/// Whether `target` is written: the left side of an assignment, or deleted.
pub(crate) fn is_written(target: Node<'_>) -> bool {
    let Some(parent) = target.parent() else {
        return false;
    };
    match parent.kind() {
        "assignment_expression"
        | "augmented_assignment_expression"
        | "assignment"
        | "augmented_assignment" => parent
            .child_by_field_name("left")
            .is_some_and(|l| l.id() == target.id()),
        "update_expression" | "delete_statement" => true,
        "unary_expression" => parent
            .child_by_field_name("operator")
            .is_some_and(|o| o.kind() == "delete"),
        _ => false,
    }
}

/// The default of a parameter, `at` the name it declares: `max = 500`, `limit: int = 500`.
fn parameter_default(at: Node<'_>) -> Option<Node<'_>> {
    let parent = at.parent()?;
    match parent.kind() {
        "assignment_pattern" | "object_assignment_pattern" => parent.child_by_field_name("right"),
        "required_parameter"
        | "optional_parameter"
        | "default_parameter"
        | "typed_default_parameter" => parent.child_by_field_name("value"),
        _ => None,
    }
}
