//! Names that are nearly the same.

/// Words of a field the model fills to think, or to tell people what it does.
pub(super) const THOUGHTS: &[&str] = &[
    "reason",
    "reasoning",
    "rationale",
    "explanation",
    "explain",
    "thought",
    "thoughts",
    "thinking",
    "justification",
    "why",
];

/// The words of a name: `get_order`, `getOrder` and `GetOrder` have the same.
pub(in crate::tool_ends) fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![String::new()];
    let mut was_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (was_lower && c.is_uppercase()) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            if let Some(last) = words.last_mut() {
                last.extend(c.to_lowercase());
            }
        }
        was_lower = c.is_lowercase() || c.is_numeric();
    }
    words.retain(|w| !w.is_empty());
    words
}

pub(super) fn spelled_alike(one: &str, other: &str) -> bool {
    words(one).concat() == words(other).concat()
}

/// The name that shares the most words with `name`, one in another spelling before all. `None`
/// when no name shares any.
pub(in crate::tool_ends) fn closest<'a>(
    name: &str,
    others: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let own = words(name);
    others
        .map(|other| {
            let shared = words(other).iter().filter(|w| own.contains(w)).count();
            let score = if spelled_alike(name, other) {
                usize::MAX
            } else {
                shared
            };
            (score, other)
        })
        .filter(|(score, _)| *score > 0)
        // The first of several that are equally close, whatever the order they were found in.
        .max_by(|(a, x), (b, y)| a.cmp(b).then(y.cmp(x)))
        .map(|(_, other)| other)
}
