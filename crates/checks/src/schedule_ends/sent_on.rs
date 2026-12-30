//! Where a rule sends an address: `/api/cron/:job` to `/api/jobs/:job`.

use std::collections::BTreeMap;

/// The two ends of a rule, when both are paths and all their signs are read.
pub(super) fn way(source: Option<&str>, destination: Option<&str>) -> Option<(String, String)> {
    let (source, destination) = (source?, destination?);
    let is_path =
        |text: &str| text.starts_with('/') && !text.contains(['(', '{', '?', '#', '$', '\\']);
    (is_path(source) && is_path(destination)).then(|| (source.to_string(), destination.to_string()))
}

/// What the address `segments` becomes, or `None` when a part of the target isn't known.
pub(super) fn target(source: &str, destination: &str, segments: &[String]) -> Option<Vec<String>> {
    let parts = |text: &'_ str| -> Vec<String> {
        let all = text.split('/').filter(|s| !s.is_empty());
        all.map(str::to_string).collect()
    };
    let mut found: BTreeMap<String, &[String]> = BTreeMap::new();
    let source = parts(source);
    for (i, part) in source.iter().enumerate() {
        let Some(name) = part.strip_prefix(':') else {
            // Only whole parts have a name here.
            if part.contains([':', '*', '+']) {
                return None;
            }
            continue;
        };
        let value = match name.strip_suffix(['*', '+']) {
            // It takes the rest.
            Some(_) if i + 1 == source.len() => segments.get(i..)?,
            Some(_) => return None,
            None => segments.get(i..=i)?,
        };
        found.insert(name.trim_end_matches(['*', '+']).to_string(), value);
    }
    let mut target = Vec::new();
    for part in parts(destination) {
        match part.strip_prefix(':') {
            Some(name) => {
                target.extend_from_slice(found.get(name.trim_end_matches(['*', '+']))?);
            }
            None if part.contains([':', '*', '+']) => return None,
            None => target.push(part),
        }
    }
    Some(target)
}
