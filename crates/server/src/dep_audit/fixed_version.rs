//! Which version fixes an advisory for the version a project has installed.
//!
//! One advisory often covers several release lines and several packages: vite's 5.4, 6.3 and 7.0
//! lines each have their own patch, and one entry can name a second package beside it. The
//! version to name is the one of THIS package's range that holds the installed version. Taking
//! the smallest of all of them named versions below the installed one.
//!
//! Three answers exist and are never mixed up ([`FixedVersion`]): a version, no version yet, and
//! not known. The last one is for an advisory whose versions cannot be read and for an inspection
//! saved before this was right, whose stored version is not above the installed one
//! ([`correct_saved`]). Such a row names no version and does not claim that none exists.

use std::cmp::Ordering;

use super::versions::Scheme;
use super::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;

/// The row capture that holds the version that fixes the row's advisory.
pub(crate) const FIXED_VERSION_CAPTURE: &str = "osv_fixed_version";

/// The row capture that says the version that fixes the advisory is not known.
pub(crate) const FIXED_UNKNOWN_CAPTURE: &str = "osv_fixed_unknown";

/// The row capture that holds the package's ecosystem and the versions the advisory affects:
/// `npm;0..5.4.21;6.0.0..6.3.4`, with `1.0.0..=1.9.0` where the advisory names the last affected
/// version and `2.0.0..` where nothing ends the range. One upgrade is checked with it against
/// every advisory of the package ([`one_version`]).
pub(crate) const AFFECTED_CAPTURE: &str = "osv_affected_versions";

/// What a row's text says after the package when the patched version is not known.
const UNKNOWN_CLAUSE: &str = ", see the advisory for the patched version";

/// What an advisory says about the version that fixes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixedVersion {
    In(String),
    /// No release fixes it for the installed version.
    NoneYet,
    /// The advisory's versions or the installed one cannot be read.
    Unknown,
}

/// A run of affected versions: from the first affected one (`None`: from the start) to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    from: Option<String>,
    end: End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum End {
    /// The first version that is not affected.
    Fixed(String),
    /// The last version known to be affected.
    Last(String),
    Open,
}

impl Span {
    /// Whether `version` is affected. `None` when it cannot be compared.
    fn holds(&self, scheme: Scheme, version: &str) -> Option<bool> {
        let after_start = match &self.from {
            None => true,
            Some(from) => scheme.order(version, from)? != Ordering::Less,
        };
        let before_end = match &self.end {
            End::Open => true,
            End::Fixed(end) => scheme.order(version, end)? == Ordering::Less,
            End::Last(end) => scheme.order(version, end)? != Ordering::Greater,
        };
        Some(after_start && before_end)
    }

    fn encode(&self) -> String {
        let from = self.from.as_deref().unwrap_or("0");
        match &self.end {
            End::Fixed(end) => format!("{from}..{end}"),
            End::Last(end) => format!("{from}..={end}"),
            End::Open => format!("{from}.."),
        }
    }

    fn decode(s: &str) -> Option<Span> {
        let (from, end) = s.split_once("..")?;
        Some(Span {
            from: (from != "0").then(|| from.to_string()),
            end: match end.strip_prefix('=') {
                Some(last) => End::Last(last.to_string()),
                None if end.is_empty() => End::Open,
                None => End::Fixed(end.to_string()),
            },
        })
    }
}

/// The versions one advisory affects of one package.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Affected {
    scheme: Scheme,
    ecosystem: String,
    spans: Vec<Span>,
}

impl Affected {
    /// Whether the advisory still affects `version`. A version that cannot be compared is not
    /// said to be affected.
    fn holds(&self, version: &str) -> bool {
        self.spans
            .iter()
            .any(|s| s.holds(self.scheme, version) == Some(true))
    }

    pub(super) fn encode(&self) -> String {
        std::iter::once(self.ecosystem.clone())
            .chain(self.spans.iter().map(Span::encode))
            .collect::<Vec<_>>()
            .join(";")
    }

    /// What a row stores. A row saved before this was stored has the order of its lockfile's
    /// versions and no affected ones.
    pub(crate) fn of(f: &Finding) -> Affected {
        let Some(stored) = f.captures.get(AFFECTED_CAPTURE) else {
            return Affected {
                scheme: Scheme::of_file(&f.path),
                ..Affected::default()
            };
        };
        let mut parts = stored.split(';');
        let ecosystem = parts.next().unwrap_or_default().to_string();
        Affected {
            scheme: Scheme::of_ecosystem(&ecosystem),
            ecosystem,
            spans: parts.filter_map(Span::decode).collect(),
        }
    }
}

/// The version that fixes `vuln` for `name` at `installed`, and the versions it affects.
pub(super) fn of_advisory(
    vuln: &serde_json::Value,
    name: &str,
    ecosystem: &str,
    installed: &str,
) -> (FixedVersion, Affected) {
    let list = |v: &serde_json::Value, key: &str| -> Vec<serde_json::Value> {
        v.get(key)
            .and_then(|a| a.as_array())
            .cloned()
            .unwrap_or_default()
    };
    let scheme = Scheme::of_ecosystem(ecosystem);
    let mut spans: Vec<Span> = Vec::new();
    let mut unread = false;
    for entry in list(vuln, "affected") {
        if !is_for_package(&entry, name, ecosystem) {
            continue;
        }
        for range in list(&entry, "ranges") {
            // A GIT range names commits, not versions.
            if range.get("type").and_then(|t| t.as_str()) == Some("GIT") {
                continue;
            }
            match spans_of(scheme, &list(&range, "events")) {
                Some(found) => {
                    for span in found {
                        if !spans.contains(&span) {
                            spans.push(span);
                        }
                    }
                }
                None => unread = true,
            }
        }
    }
    let affected = Affected {
        scheme,
        ecosystem: ecosystem.to_string(),
        spans,
    };
    let installed_unread = scheme.order(installed, installed).is_none();
    let candidates: Vec<&str> = fixes(&affected).collect();
    let fixed = if installed_unread && !candidates.is_empty() {
        FixedVersion::Unknown
    } else {
        // The end of the range that holds the installed version, or the smallest fixed version
        // above it when no range does. These are one question: every smaller fixed version above
        // the installed one is inside that range and so still affected.
        match smallest(
            scheme,
            candidates.into_iter().filter(|v| {
                scheme.order(v, installed) == Some(Ordering::Greater) && !affected.holds(v)
            }),
        ) {
            Some(v) => FixedVersion::In(v.to_string()),
            None if unread => FixedVersion::Unknown,
            None => FixedVersion::NoneYet,
        }
    };
    (fixed, affected)
}

/// The versions `affected` names as the first one that is not affected.
fn fixes(affected: &Affected) -> impl Iterator<Item = &str> {
    affected.spans.iter().filter_map(|s| match &s.end {
        End::Fixed(v) => Some(v.as_str()),
        _ => None,
    })
}

fn smallest<'a>(scheme: Scheme, versions: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    versions.min_by(|a, b| scheme.order(a, b).unwrap_or(Ordering::Equal))
}

/// Whether an `affected` entry is about this package. An entry that names no package can only be
/// about the one the advisory was matched to.
fn is_for_package(entry: &serde_json::Value, name: &str, ecosystem: &str) -> bool {
    let Some(package) = entry.get("package") else {
        return true;
    };
    let text = |key: &str| package.get(key).and_then(|v| v.as_str()).unwrap_or("");
    let base = |e: &str| {
        e.split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    };
    let same_ecosystem = ecosystem.is_empty() || base(text("ecosystem")) == base(ecosystem);
    same_ecosystem && one_name(text("name"), ecosystem) == one_name(name, ecosystem)
}

/// A package name as its registry compares it.
fn one_name(name: &str, ecosystem: &str) -> String {
    match ecosystem.to_ascii_lowercase().as_str() {
        "pypi" => name
            .to_ascii_lowercase()
            .split(['-', '_', '.'])
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-"),
        "nuget" | "packagist" => name.to_ascii_lowercase(),
        _ => name.to_string(),
    }
}

/// The affected runs of one range, from its events in version order. `None` when a version in it
/// cannot be read.
fn spans_of(scheme: Scheme, events: &[serde_json::Value]) -> Option<Vec<Span>> {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Kind {
        // At one version a range ends before the next one starts, and a last affected version
        // is still inside the range that starts at it.
        Fixed,
        Introduced,
        Last,
    }
    let mut read: Vec<(Kind, &str)> = Vec::new();
    for event in events {
        for (key, kind) in [
            ("introduced", Kind::Introduced),
            ("fixed", Kind::Fixed),
            ("last_affected", Kind::Last),
        ] {
            let version = event.get(key).and_then(|v| v.as_str()).map(str::trim);
            if let Some(v) = version.filter(|v| !v.is_empty()) {
                // "0" is the start of every range, whatever the ecosystem's versions look like.
                if v != "0" {
                    scheme.order(v, v)?;
                }
                read.push((kind, v));
            }
        }
    }
    read.sort_by(|(ka, a), (kb, b)| {
        let versions = match (*a, *b) {
            ("0", "0") => Ordering::Equal,
            ("0", _) => Ordering::Less,
            (_, "0") => Ordering::Greater,
            _ => scheme.order(a, b).unwrap_or(Ordering::Equal),
        };
        versions.then_with(|| ka.cmp(kb))
    });
    let mut out = Vec::new();
    // The start of the run that is open now.
    let mut open: Option<Option<String>> = None;
    // A range that names no start affects every version before its end.
    if !read.iter().any(|(k, _)| *k == Kind::Introduced) && !read.is_empty() {
        open = Some(None);
    }
    for (kind, v) in read {
        let end = match kind {
            Kind::Introduced => {
                if open.is_none() {
                    open = Some((v != "0").then(|| v.to_string()));
                }
                continue;
            }
            Kind::Fixed => End::Fixed(v.to_string()),
            Kind::Last => End::Last(v.to_string()),
        };
        if let Some(from) = open.take() {
            out.push(Span { from, end });
        }
    }
    if let Some(from) = open {
        out.push(Span {
            from,
            end: End::Open,
        });
    }
    Some(out)
}

/// What a dependency row says about the version that fixes its advisory. The one reader of the
/// captures: a blank version is no version.
pub(crate) fn stated(f: &Finding) -> FixedVersion {
    stated_in(&f.captures)
}

pub(crate) fn stated_in(captures: &std::collections::BTreeMap<String, String>) -> FixedVersion {
    match captures.get(FIXED_VERSION_CAPTURE).map(|v| v.trim()) {
        Some(v) if !v.is_empty() => FixedVersion::In(v.to_string()),
        _ if captures.contains_key(FIXED_UNKNOWN_CAPTURE) => FixedVersion::Unknown,
        _ => FixedVersion::NoneYet,
    }
}

/// The version of a row that states one.
pub(crate) fn stated_version(f: &Finding) -> Option<String> {
    match stated(f) {
        FixedVersion::In(v) => Some(v),
        _ => None,
    }
}

/// One advisory of a package: the version installed, the one that fixes it, and the versions it
/// affects.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Need {
    pub installed: String,
    pub fixed: String,
    pub affected: Affected,
}

impl Need {
    /// Whether the package at `version` no longer has this advisory.
    pub(crate) fn is_met_by(&self, version: &str) -> bool {
        self.affected.scheme.order(version, &self.fixed) != Some(Ordering::Less)
            && !self.affected.holds(version)
    }
}

/// The one version that fixes every advisory in `needs`, all of one package: the lowest version
/// any of them names that is above every installed one and that none of them affects. The highest
/// fixed version is not always it: a patch of one release line can be inside the range another
/// advisory affects. When no named version meets them all it is the highest fixed one, and
/// [`Need::is_met_by`] tells which advisories stay open. `None` when `needs` is empty.
pub(crate) fn one_version<'a>(needs: impl IntoIterator<Item = &'a Need>) -> Option<String> {
    let needs: Vec<&Need> = needs.into_iter().collect();
    let scheme = needs.first()?.affected.scheme;
    let named = needs
        .iter()
        .flat_map(|n| std::iter::once(n.fixed.as_str()).chain(fixes(&n.affected)));
    let meets_all = |v: &&str| {
        needs.iter().all(|n| {
            n.is_met_by(v)
                && scheme
                    .order(v, &n.installed)
                    .is_none_or(|o| o == Ordering::Greater)
        })
    };
    if let Some(v) = smallest(
        scheme,
        named
            .filter(|v| scheme.order(v, v).is_some())
            .filter(meets_all),
    ) {
        return Some(v.to_string());
    }
    needs
        .iter()
        .map(|n| n.fixed.as_str())
        .max_by(|a, b| {
            scheme.order(a, b).unwrap_or_else(|| {
                crate::dep_upgrade_groups::version_key(a)
                    .cmp(&crate::dep_upgrade_groups::version_key(b))
            })
        })
        .map(str::to_string)
}

/// The clause a row's detail ends with.
pub(super) fn clause(fixed: &FixedVersion) -> String {
    match fixed {
        FixedVersion::In(v) => format!(", fixed in {v}"),
        FixedVersion::NoneYet => ", no patched version available yet".to_string(),
        FixedVersion::Unknown => UNKNOWN_CLAUSE.to_string(),
    }
}

/// What to do about a package whose patched version is not known.
pub(crate) fn unknown_action(package: &str) -> String {
    format!(
        "Move {package} to the patched version its advisory names, or a later one. This \
         inspection does not state that version."
    )
}

/// Take the version of a row saved by an earlier build away when it cannot fix the row: that
/// build stored the smallest fixed version of the whole advisory, which is often below the
/// installed one. The right version is not in the saved row, so the row then names none. A
/// version above the installed one is that range's own and stays. Returns whether the row changed.
pub(crate) fn correct_saved(f: &mut Finding) -> bool {
    if f.rule_id != DEP_AUDIT_RULE_ID {
        return false;
    }
    let Some(fixed) = stated_version(f) else {
        return false;
    };
    let Some((package, installed)) = crate::dep_upgrade_groups::coordinate(f) else {
        return false;
    };
    // A row that states no installed version has nothing to compare with.
    if installed.trim().is_empty()
        || Affected::of(f).scheme.order(&fixed, &installed) == Some(Ordering::Greater)
    {
        return false;
    }
    f.captures.remove(FIXED_VERSION_CAPTURE);
    f.captures
        .insert(FIXED_UNKNOWN_CAPTURE.to_string(), "yes".to_string());
    let old = clause(&FixedVersion::In(fixed));
    if let Some(at) = f.detail.rfind(&old) {
        f.detail.replace_range(at..at + old.len(), UNKNOWN_CLAUSE);
    }
    f.fix_specific = Some(unknown_action(&package));
    true
}

#[cfg(test)]
#[path = "fixed_version_tests.rs"]
mod tests;
