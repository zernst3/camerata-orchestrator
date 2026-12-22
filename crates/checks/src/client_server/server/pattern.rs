//! An address a server answers, segment by segment, as each framework writes it.

/// One part of an address pattern.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Text(String),
    /// One segment of any value (`:id`, `[id]`, `{id}`), also when text stands beside the value.
    One,
    /// One segment or none (`:id?`).
    Optional,
    /// One or more segments (`[...slug]`, `/*splat`).
    Many,
    /// Any number of segments (`[[...slug]]`, `/*`).
    ManyOrNone,
}

/// A pattern: `/orders/:id`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Pattern(pub Vec<Part>);

/// How a framework writes a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// Express 4 and 5, and Nest on it.
    Express,
    Fastify,
    Hono,
    /// FastAPI and descriptions in OpenAPI's form.
    Braces,
}

impl Pattern {
    /// `text` in the framework's own signs, or `None` when it uses signs that are not read, such
    /// as a regular expression.
    pub(crate) fn parse(text: &str, dialect: Dialect) -> Option<Self> {
        let mut parts = Vec::new();
        let segments = segments(text)?;
        let last = segments.len().saturating_sub(1);
        for (i, segment) in segments.iter().enumerate() {
            let part = match dialect {
                Dialect::Express => express(segment)?,
                Dialect::Fastify => fastify(segment, i == last)?,
                Dialect::Hono => hono(segment, i == last)?,
                Dialect::Braces => braces(segment)?,
            };
            parts.push(part);
        }
        Some(Pattern(parts))
    }

    pub(crate) fn join(&self, below: &Pattern) -> Pattern {
        Pattern(self.0.iter().chain(&below.0).cloned().collect())
    }

    /// Whether an address of this pattern may lie at or below `above`.
    pub(crate) fn may_lie_below(&self, above: &Pattern) -> bool {
        for (i, part) in above.0.iter().enumerate() {
            match (part, self.0.get(i)) {
                (Part::Many | Part::ManyOrNone | Part::Optional, _)
                | (_, Some(Part::Many | Part::ManyOrNone | Part::Optional)) => return true,
                (_, None) => return false,
                (Part::Text(a), Some(Part::Text(b))) if !a.eq_ignore_ascii_case(b) => return false,
                _ => {}
            }
        }
        true
    }

    /// Whether it answers everything below some point: `/files/*`.
    pub fn is_catch_all(&self) -> bool {
        matches!(self.0.last(), Some(Part::Many | Part::ManyOrNone))
    }

    /// The pattern as a reader sees it: `/orders/{value}`.
    pub fn shown(&self) -> String {
        if self.0.is_empty() {
            return "/".to_string();
        }
        self.0
            .iter()
            .map(|p| match p {
                Part::Text(text) => format!("/{text}"),
                Part::One => "/{value}".to_string(),
                Part::Optional => "/{value?}".to_string(),
                Part::Many => "/{one or more}".to_string(),
                Part::ManyOrNone => "/{anything}".to_string(),
            })
            .collect()
    }
}

/// The segments between slashes; a slash inside brackets belongs to its segment.
fn segments(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut one = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth = depth.checked_sub(1)?,
            '/' if depth == 0 => {
                if !one.is_empty() {
                    out.push(std::mem::take(&mut one));
                }
                continue;
            }
            // `/{/:id}`: a group that starts a segment of its own.
            _ => {}
        }
        one.push(c);
    }
    if depth > 0 {
        return None;
    }
    if !one.is_empty() {
        out.push(one);
    }
    // `/files{/:name}` is two segments, the second one optional.
    Some(
        out.into_iter()
            .flat_map(|s| match s.find("{/") {
                Some(at) if at > 0 => vec![s[..at].to_string(), s[at..].to_string()],
                _ => vec![s],
            })
            .collect(),
    )
}

fn express(segment: &str) -> Option<Part> {
    if let Some(group) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        // `{*splat}`, `{/:id}` and `{/text}`: what stands in it may be missing.
        let inner = group.trim_start_matches('/');
        if inner.contains(['{', '/']) {
            return None;
        }
        return match inner.strip_prefix('*') {
            Some(_) => Some(Part::ManyOrNone),
            None => Some(Part::Optional),
        };
    }
    if segment == "*" {
        return Some(Part::ManyOrNone);
    }
    if segment.starts_with('*') && is_word(&segment[1..]) {
        return Some(Part::Many);
    }
    if segment.contains('*') {
        return None;
    }
    if segment.contains(':') {
        // The rule behind `:id(\\d+)` narrows the value, so any value is the wider reading.
        let plain = without_groups(segment, '(', ')');
        if plain.contains(['[', '+', '|']) {
            return None;
        }
        return match plain.strip_suffix('?') {
            Some(rest) if rest.starts_with(':') && is_word(&rest[1..]) => Some(Part::Optional),
            Some(_) => None,
            None if plain.contains('?') => None,
            None => Some(Part::One),
        };
    }
    if segment.contains(['(', '[', '+', '?', '|', '{', '\\', '^', '$']) {
        return None;
    }
    Some(Part::Text(segment.to_string()))
}

fn fastify(segment: &str, last: bool) -> Option<Part> {
    if segment.contains('*') {
        return (segment == "*" && last).then_some(Part::ManyOrNone);
    }
    if !segment.contains(':') {
        return Some(Part::Text(segment.to_string()));
    }
    // `::` is a plain colon.
    if segment.contains("::") {
        return None;
    }
    let plain = without_groups(segment, '(', ')');
    Some(match plain.strip_suffix('?') {
        Some(_) if last => Part::Optional,
        Some(_) => return None,
        None => Part::One,
    })
}

fn hono(segment: &str, last: bool) -> Option<Part> {
    if segment == "*" {
        return Some(if last { Part::ManyOrNone } else { Part::One });
    }
    if let Some(name) = segment.strip_prefix(':') {
        let (name, rule) = match name.split_once('{') {
            Some((name, rule)) => (name, Some(rule.strip_suffix('}')?)),
            None => (name, None),
        };
        return Some(match rule {
            // The rule may take slashes in: `{.+\\.png}`.
            Some(rule) if rule.contains('.') || rule.contains('/') || rule.contains('^') => {
                Part::Many
            }
            _ if name.ends_with('?') => Part::Optional,
            _ => Part::One,
        });
    }
    if segment.contains(['*', '{']) {
        return None;
    }
    Some(Part::Text(segment.to_string()))
}

fn braces(segment: &str) -> Option<Part> {
    let Some(start) = segment.find('{') else {
        return Some(Part::Text(segment.to_string()));
    };
    let end = segment.rfind('}')?;
    let inner = segment.get(start + 1..end)?;
    Some(if inner.ends_with(":path") {
        Part::ManyOrNone
    } else {
        Part::One
    })
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn without_groups(text: &str, open: char, close: char) -> String {
    let mut depth = 0usize;
    text.chars()
        .filter(|c| {
            if *c == open {
                depth += 1;
                return false;
            }
            if *c == close {
                depth = depth.saturating_sub(1);
                return false;
            }
            depth == 0
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, dialect: Dialect) -> String {
        Pattern::parse(text, dialect).map_or("not read".to_string(), |p| p.shown())
    }

    #[test]
    fn express_signs_of_both_versions_are_read_and_a_regular_expression_is_not() {
        let read = |text| shown(text, Dialect::Express);
        assert_eq!(read("/"), "/");
        assert_eq!(read("/orders/:id"), "/orders/{value}");
        assert_eq!(read("orders/"), "/orders");
        assert_eq!(read("/orders/:id(\\d+)"), "/orders/{value}");
        assert_eq!(read("/flights/:from-:to"), "/flights/{value}");
        assert_eq!(read("/orders/:id?"), "/orders/{value?}");
        assert_eq!(read("/files/*"), "/files/{anything}");
        assert_eq!(read("/files/*splat"), "/files/{one or more}");
        assert_eq!(read("/{*splat}"), "/{anything}");
        assert_eq!(read("/files{/:name}"), "/files/{value?}");
        assert_eq!(read("/a-b.json"), "/a-b.json");
        for signs in [
            "/ab?cd",
            "/ab+cd",
            "/ab*cd",
            "/ab(cd)?e",
            "/[ab]",
            "/a(",
            "/:id+",
        ] {
            assert_eq!(read(signs), "not read", "{signs}");
        }
    }

    #[test]
    fn fastify_hono_and_braces_have_signs_of_their_own() {
        let fastify = |text| shown(text, Dialect::Fastify);
        assert_eq!(
            fastify("/near/:lat-:lng/radius/:r"),
            "/near/{value}/radius/{value}"
        );
        assert_eq!(fastify("/posts/:id?"), "/posts/{value?}");
        assert_eq!(fastify("/a/*"), "/a/{anything}");
        assert_eq!(fastify("/a/:id?/b"), "not read");
        let hono = |text| shown(text, Dialect::Hono);
        assert_eq!(
            hono("/posts/:date{[0-9]+}/:title"),
            "/posts/{value}/{value}"
        );
        assert_eq!(hono("/files/:name{.+\\.png}"), "/files/{one or more}");
        assert_eq!(hono("/api/:type?"), "/api/{value?}");
        assert_eq!(hono("/wild/*/card"), "/wild/{value}/card");
        assert_eq!(hono("/api/*"), "/api/{anything}");
        let braces = |text| shown(text, Dialect::Braces);
        assert_eq!(braces("/items/{item_id}"), "/items/{value}");
        assert_eq!(braces("/files/{file_path:path}"), "/files/{anything}");
        assert_eq!(braces("/files/{open"), "not read");
    }
}
