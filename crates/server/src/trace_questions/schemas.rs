//! What a schema lets through. `bodySchema.parse(body)` is a check of the path only when the schema
//! names the path and keeps it to an id, a number, a list or a pattern: any text is still any text.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::entire::fields_of;
use super::judge::Judge;
use super::made::{calls_in, root_of, As, Call};
use super::patterns::is_tight;
use super::source::{parts, Source};
use super::suppliers::last_name;

/// Schemas that name others are followed so far.
const DEEPEST: usize = 4;

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

/// Whether a call asks a schema: `bodySchema.safeParse`.
pub(super) fn is_asked(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"\.(?:parse|parseAsync|safeParse|safeParseAsync|validateSync|validateAsync|isValidSync|model_validate|parse_obj)$";
    is_like(&FIND, look, chain) && !super::checkers::reads_a_text(chain)
}

/// Whether the type of one field keeps wrong values out.
fn keeps_out(code: &str) -> bool {
    static ANY: OnceLock<Option<Regex>> = OnceLock::new();
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    static TYPE: OnceLock<Option<Regex>> = OnceLock::new();
    let any = r"\b(?:any|unknown|union|or|catch|transform|preprocess|custom|instanceof|Any|Union)\s*[(\[]|\bAny\b|\|\s*str\b|\bstr\s*\|";
    if is_like(&ANY, any, code) {
        return false;
    }
    if is_like(&PATTERN, r"\b(?:regex|matches|pattern)\s*[(=]", code) {
        return is_tight(code, false);
    }
    let limited = r"(?x)\b(?:enum|nativeEnum|literal|uuid|uuidv\d|guid|number|int|int32|float|boolean|bigint
          |date|datetime|cuid2?|ulid|nanoid|email|ip|ipv4|ipv6|oneOf|valid|picklist)\s*\(
        | :\s*(?:Optional\[\s*)?(?:(?:uuid\.)?UUID\d?|int|float|bool|Decimal|(?:datetime\.)?(?:date|datetime)
          |Literal\s*\[|\w+Enum\b)";
    is_like(&TYPE, limited, code)
}

impl Judge<'_> {
    /// Whether the schema that `call` asks keeps every one of `fields` it names to something that
    /// can't be any text, and names one of them.
    pub(super) fn is_limited(
        &self,
        source: &Source,
        call: &Call,
        fields: &BTreeSet<String>,
        uses: &[(Range<usize>, As)],
    ) -> bool {
        // A field that goes on and that the schema doesn't name is any text.
        let (mut own, mut is_all) = (BTreeSet::new(), uses.is_empty());
        for (used, is) in uses {
            let (more, is_whole) = fields_of(source, call, used, *is);
            is_all |= is_whole || more.is_empty();
            own.extend(more);
        }
        let mut own = own.into_iter();
        self.is_limited_in(source, call, fields)
            && own.all(|field| self.is_limited_in(source, call, &BTreeSet::from([field])))
            && !(is_all && self.lets_others_in(source, call))
    }

    /// Whether the schema hands on fields that it doesn't name.
    fn lets_others_in(&self, source: &Source, call: &Call) -> bool {
        static LOOSE: OnceLock<Option<Regex>> = OnceLock::new();
        let is_loose = |code: &str| {
            let look = r#"\.passthrough\(|\.loose\(|\b[lL]ooseObject\(|\)\s*\.unknown\(|extra\s*=\s*["']?(?:Extra\.)?allow|["']extra["']\s*:\s*["']allow"#;
            is_like(&LOOSE, look, code)
                || code.contains("yup.object") && !code.contains("noUnknown")
        };
        if is_loose(&source.code[call.start..call.close]) {
            return true;
        }
        let mut names: Vec<String> = call.chain.split('.').map(str::to_string).collect();
        let mut seen = BTreeSet::new();
        while let Some(name) = names.pop() {
            if seen.len() > 20 || !seen.insert(name.clone()) {
                continue;
            }
            for one in self.suppliers.definitions(&name) {
                let Some(source) = self.source(&one.path) else {
                    return true;
                };
                let from = source.line_range(one.from).start;
                let mut to = source.line_range(one.to).end.max(source.end_of(from));
                if source.by_indent {
                    let below = (one.to + 1..).map(|n| source.line_range(n));
                    let below = below.take_while(|line| {
                        line.start < source.bare.len()
                            && (source.indent(line.start) > source.indent(from)
                                || source.bare[line.clone()].trim().is_empty())
                    });
                    to = below.last().map_or(to, |line| line.end);
                }
                let code = &source.code[from..to];
                if is_loose(code) {
                    return true;
                }
                let is_schema = |word: &&str| {
                    let word = word.to_ascii_lowercase();
                    word.contains("schema") || word.contains("shape")
                };
                names.extend(
                    super::source::words(code)
                        .filter(is_schema)
                        .map(str::to_string),
                );
            }
        }
        false
    }

    fn is_limited_in(&self, source: &Source, call: &Call, fields: &BTreeSet<String>) -> bool {
        const PACKAGES: &[&str] = &["z", "yup", "Joi", "joi", "v", "t", "s", "zod"];
        let object = call.chain.rsplit_once('.').map_or("", |(object, _)| object);
        if PACKAGES.contains(&root_of(object)) {
            let end = source.bare[call.start..call.open].rfind('.').unwrap_or(0);
            return self.limits(source, &(call.start..call.start + end), fields, 0) == Some(true);
        }
        !object.is_empty() && self.limits_by_name(last_name(object), fields, 0) == Some(true)
    }

    /// The same for every definition of a name.
    fn limits_by_name(&self, name: &str, fields: &BTreeSet<String>, depth: usize) -> Option<bool> {
        if depth > DEEPEST {
            return Some(false);
        }
        let all = self.suppliers.definitions(name);
        let each = all.iter().map(|one| {
            let source = self.source(&one.path)?;
            let from = source.line_range(one.from).start;
            let mut to = source.line_range(one.to).end;
            if source.by_indent {
                // The fields of a class stand below its name.
                let own = source.indent(from);
                let below = (one.to + 1..).map(|n| source.line_range(n));
                let below = below.take_while(|line| {
                    let text = &source.bare[line.clone()];
                    line.start < source.bare.len()
                        && (text.trim().is_empty() || source.indent(line.start) > own)
                });
                to = below.last().map_or(to, |line| line.end);
            }
            self.limits(&source, &(from..to), fields, depth)
        });
        let each: Option<Vec<bool>> = each.collect();
        each.filter(|each| !each.is_empty())
            .map(|each| each.iter().all(|is_limited| *is_limited))
    }

    /// `Some(false)` when a field may be any text, and `None` when the code names none of them.
    fn limits(
        &self,
        source: &Source,
        range: &Range<usize>,
        fields: &BTreeSet<String>,
        depth: usize,
    ) -> Option<bool> {
        if depth > DEEPEST {
            return Some(false);
        }
        let entries = entries(source, range);
        if entries.is_empty() {
            return Some(self.one_is_limited(source, range, depth));
        }
        let mut found = None;
        // What is put onto a schema later holds: `.extend({ path: z.string() })`, `.merge(base)`.
        const PUTS_ON: &[&str] = &["extend", "safeExtend", "augment", "merge", "concat"];
        const OPENS: &[&str] = &[
            "and",
            "or",
            "catchall",
            "transform",
            "pipe",
            "preprocess",
            "catch",
            "omit",
        ];
        let is_outside = |at: usize| {
            let mut pairs = source.pairs.iter().filter(|p| range.contains(&p.open));
            !pairs.any(|p| p.open < at && at < p.close)
        };
        for call in calls_in(source, range) {
            if !is_outside(call.open) {
                continue;
            }
            let args = call.open + 1..call.close;
            let one = match call.last() {
                last if OPENS.contains(&last) => Some(false),
                last if PUTS_ON.contains(&last) => {
                    let name = source.bare[args.clone()].trim();
                    if entries_of(source, &args) {
                        self.limits(source, &args, fields, depth + 1)
                    } else if self.suppliers.definitions(last_name(name)).is_empty() {
                        Some(false)
                    } else {
                        self.limits_by_name(last_name(name), fields, depth + 1)
                    }
                }
                _ => None,
            };
            if let Some(one) = one {
                found = Some(found.unwrap_or(true) && one);
            }
        }
        for (key, own) in entries {
            let inner = entries_of(source, &own);
            let one = if inner {
                self.limits(source, &own, fields, depth + 1)
            } else if fields.contains(&key) {
                Some(self.one_is_limited(source, &own, depth))
            } else {
                None
            };
            if let Some(one) = one {
                found = Some(found.unwrap_or(true) && one);
            }
        }
        found
    }

    /// Whether the type in `range`, or the one that it names, keeps wrong values out.
    fn one_is_limited(&self, source: &Source, range: &Range<usize>, depth: usize) -> bool {
        static NAME: OnceLock<Option<Regex>> = OnceLock::new();
        let code = source.code[range.clone()].trim();
        if keeps_out(code) {
            return true;
        }
        // `path: pathSchema.optional()`
        let look = r"^(?:\w+\s*:\s*)?([A-Za-z_]\w*)(?:\.(?:optional|nullable|nullish|describe|trim)\([^()]*\))*$";
        let look = NAME.get_or_init(|| Regex::new(look).ok()).as_ref();
        let name = look.and_then(|look| look.captures(code));
        name.is_some_and(|name| {
            self.limits_by_name(&name[1], &BTreeSet::new(), depth + 1) == Some(true)
        })
    }
}

fn entries_of(source: &Source, range: &Range<usize>) -> bool {
    !entries(source, range).is_empty()
}

/// The fields that the outermost object or class in `range` names, each with its type.
fn entries(source: &Source, range: &Range<usize>) -> Vec<(String, Range<usize>)> {
    let mut found = Vec::new();
    let mut add = |own: Range<usize>| {
        let text = &source.code[own.clone()];
        let Some((key, _)) = text.split_once(':') else {
            return;
        };
        let end = own.start + key.len() + 1;
        let key = key.trim().trim_matches(['"', '\'']);
        if !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        {
            // The sign belongs to the types of Python: `path: UUID`.
            found.push((
                key.to_string(),
                end - 1 + usize::from(!source.by_indent)..own.end,
            ));
        }
    };
    if source.by_indent {
        for n in source.line(range.start) + 1..=source.line(range.end.saturating_sub(1)) {
            add(source.line_range(n));
        }
        return found;
    }
    let inside = source.pairs.iter();
    let inside = inside.filter(|p| range.contains(&p.open) && p.close < range.end);
    let object = inside
        .filter(|p| source.bare[p.open..].starts_with('{'))
        .min_by_key(|p| p.open);
    let Some(object) = object else {
        return found;
    };
    let mut from = object.open + 1;
    for part in parts(&source.bare[from..object.close]) {
        let own = from..from + part.len();
        from = own.end + 1;
        add(own);
    }
    found
}
