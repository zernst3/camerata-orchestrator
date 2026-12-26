//! The shared model the Firestore / Storage rules read: one [`Site`] per `allow`, with its
//! condition classified, plus path helpers (root detection, public vocabulary, coverage) and the
//! message plumbing every rule uses.
//!
//! The shared false-positive guards of the design (section 6) that live here:
//!
//! - **G3** exact recognisers: [`Grant`] is `Open`, `AuthOnly` or `TestMode` only when the
//!   normalised, inlined condition matches a listed form exactly.
//! - **G4** helper functions are inlined before recognition (see `rules_model`).
//! - **G5** public vocabulary: [`Site::public`].
//! - **G6** `if false` is a lock, not a grant: [`Grant::Lock`].
//! - **G8** version semantics: [`is_root`] and [`covers`].

use std::collections::BTreeSet;

use chrono::NaiveDate;

use super::config::Doubt;
use super::rules_model::Cond;
use super::rules_parse::{
    render_path, Allow, FlatBlock, MatchBlock, Method, RulesFile, Segment, Service,
    MAX_PATH_SEGMENTS,
};
use crate::arch_checker::{ArchViolation, ViolationGrade};

/// The console caveat every rules finding ends with (the RLS checker's precedent): the repository
/// file is what the next deploy makes live, but console edits never land in it.
pub(crate) const CAVEAT: &str = "This reflects the rules file in the repo. Rules edited in the Firebase console never land in the repo, so confirm against the deployed rules before treating this as settled.";

/// Added when the `firebase.json` beside a conventionally resolved file could not be read.
pub(crate) const CONFIG_UNREADABLE: &str =
    "firebase.json could not be read, so the deployed rules file could not be confirmed.";

/// Path words that mark deliberately public content (G5). A read grant on a path carrying one of
/// them is never reported by the read-side rules (a false negative by design; Firebase's own
/// examples put public files under `/public/`).
const PUBLIC_WORDS: &[&str] = &[
    "public",
    "published",
    "static",
    "assets",
    "catalog",
    "faq",
    "announcements",
    "changelog",
    "legal",
    "locales",
];

/// Names of collections whose documents give rights to the people they name, in lower case and
/// without separators (`user_roles` and `userRoles` are both `userroles`). Whoever may write there
/// can make themselves an administrator.
const RIGHTS_WORDS: &[&str] = &[
    "accessrights",
    "acl",
    "acls",
    "admin",
    "administrator",
    "administrators",
    "admins",
    "adminusers",
    "moderators",
    "permissions",
    "privileges",
    "role",
    "roles",
    "superadmins",
    "superusers",
    "userpermissions",
    "userroles",
];

/// Where a rules file came from: enough to word a finding about it.
pub(crate) trait Located {
    fn path(&self) -> &str;
    /// The database, bucket or instance the file belongs to, when `firebase.json` named one.
    fn label(&self) -> Option<&str>;
    /// The `firebase.json` beside it could not be read, so the deployed file is unconfirmed.
    fn config_unreadable(&self) -> bool;
    /// Why this file may not be the deployed one (empty when `firebase.json` names it).
    fn doubts(&self) -> &[Doubt];
}

/// A Firestore or Storage rules file that read cleanly, with where it came from.
pub(crate) struct LoadedRules {
    pub path: String,
    pub label: Option<String>,
    pub config_unreadable: bool,
    pub doubts: Vec<Doubt>,
    pub service: Service,
    pub parsed: RulesFile,
}

impl Located for LoadedRules {
    fn path(&self) -> &str {
        &self.path
    }
    fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
    fn config_unreadable(&self) -> bool {
        self.config_unreadable
    }
    fn doubts(&self) -> &[Doubt] {
        &self.doubts
    }
}

/// What an `allow` grants, by its condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grant {
    /// Unconditional.
    Open,
    /// Exactly "the caller is signed in".
    AuthOnly,
    /// The `request.time < timestamp.date(...)` scaffold, with its expiry.
    TestMode(NaiveDate),
    /// `if false`: a lock, never a grant (G6).
    Lock,
    /// Anything else: not recognised, so no finding.
    Other,
}

/// One `allow` in its block, ready for the rules.
pub(crate) struct Site<'a> {
    pub file: &'a LoadedRules,
    pub block: &'a MatchBlock,
    pub allow: &'a Allow,
    /// The condition after normalisation and helper inlining.
    pub cond: Cond,
    /// The wildcard names the block's path binds (`userId`).
    pub wildcards: Vec<String>,
    pub grant: Grant,
    pub root: bool,
    pub public: bool,
    /// The path names a collection that gives rights, such as roles or administrators.
    pub rights: bool,
}

impl Site<'_> {
    /// The block's path as a reader sees it (`/orders/{id}`).
    pub fn display_path(&self) -> String {
        display_path(&self.file.service, &self.block.effective_path)
    }

    /// `Line 7 of `firestore.rules``, plus the database or bucket when the file belongs to one.
    pub fn whereabouts(&self, line: usize) -> String {
        whereabouts(self.file, line)
    }

    /// The allow as written: `allow read, write: if true`.
    pub fn allow_text(&self) -> String {
        allow_text(self.allow)
    }
}

pub(crate) fn whereabouts(file: &impl Located, line: usize) -> String {
    match file.label() {
        Some(label) => format!("Line {line} of `{}` (the rules for `{label}`)", file.path()),
        None => format!("Line {line} of `{}`", file.path()),
    }
}

pub(crate) fn allow_text(allow: &Allow) -> String {
    let methods: Vec<&str> = allow.methods.iter().map(|m| m.as_str()).collect();
    match &allow.condition {
        Some(c) => format!("allow {}: if {c}", methods.join(", ")),
        None => format!("allow {}", methods.join(", ")),
    }
}

/// Every allow of `file` as a [`Site`].
pub(crate) fn sites<'a>(file: &'a LoadedRules) -> Vec<Site<'a>> {
    let mut out = Vec::new();
    for FlatBlock { block, scope } in file.parsed.flatten() {
        let root = is_root(&file.service, &block.effective_path);
        let public = has_public_segment(&block.effective_path);
        let rights = file.service == Service::Firestore && gives_rights(&block.effective_path);
        for allow in &block.allows {
            let cond = Cond::new(allow.condition.as_deref(), &scope);
            let grant = classify(&cond);
            out.push(Site {
                file,
                block,
                allow,
                cond,
                wildcards: scope.wildcards.clone(),
                grant,
                root,
                public,
                rights,
            });
        }
    }
    out
}

fn classify(cond: &Cond) -> Grant {
    if cond.is_false() {
        Grant::Lock
    } else if cond.is_true() {
        Grant::Open
    } else if let Some(expiry) = cond.test_mode_expiry() {
        Grant::TestMode(expiry)
    } else if cond.is_auth_only() {
        Grant::AuthOnly
    } else {
        Grant::Other
    }
}

// ── methods ─────────────────────────────────────────────────────────────────────────────────

/// `read` and `write` expanded into the methods they cover.
pub(crate) fn expand(methods: &BTreeSet<Method>) -> BTreeSet<Method> {
    let mut out = BTreeSet::new();
    for m in methods {
        match m {
            Method::Read => out.extend([Method::Get, Method::List]),
            Method::Write => out.extend([Method::Create, Method::Update, Method::Delete]),
            other => {
                out.insert(*other);
            }
        }
    }
    out
}

/// The grant lets the caller change or remove existing data.
pub(crate) fn changes_data(methods: &BTreeSet<Method>) -> bool {
    let e = expand(methods);
    e.contains(&Method::Update) || e.contains(&Method::Delete)
}

pub(crate) fn updates(methods: &BTreeSet<Method>) -> bool {
    expand(methods).contains(&Method::Update)
}

pub(crate) fn creates(methods: &BTreeSet<Method>) -> bool {
    expand(methods).contains(&Method::Create)
}

pub(crate) fn reads(methods: &BTreeSet<Method>) -> bool {
    let e = expand(methods);
    e.contains(&Method::Get) || e.contains(&Method::List)
}

/// Whether two method sets share a method once `read`/`write` are expanded.
pub(crate) fn overlap(a: &BTreeSet<Method>, b: &BTreeSet<Method>) -> bool {
    let (ea, eb) = (expand(a), expand(b));
    ea.intersection(&eb).next().is_some()
}

/// `create, change and delete` (or with `or`).
pub(crate) fn write_verbs(methods: &BTreeSet<Method>, joiner: &str) -> String {
    let e = expand(methods);
    let mut verbs = Vec::new();
    if e.contains(&Method::Create) {
        verbs.push("create");
    }
    if e.contains(&Method::Update) {
        verbs.push("change");
    }
    if e.contains(&Method::Delete) {
        verbs.push("delete");
    }
    join_words(&verbs, joiner)
}

/// `read, create, change, delete`: the verbs a method set grants, reads first.
fn verb_list(methods: &BTreeSet<Method>) -> Vec<&'static str> {
    let e = expand(methods);
    let mut verbs = Vec::new();
    if e.contains(&Method::Get) || e.contains(&Method::List) {
        verbs.push("read");
    }
    if e.contains(&Method::Create) {
        verbs.push("create");
    }
    if e.contains(&Method::Update) {
        verbs.push("change");
    }
    if e.contains(&Method::Delete) {
        verbs.push("delete");
    }
    verbs
}

/// Every verb spelled out: `read, create, change and delete`.
pub(crate) fn verbs(methods: &BTreeSet<Method>, joiner: &str) -> String {
    join_words(&verb_list(methods), joiner)
}

/// `read and write` when the methods cover both fully, otherwise the verbs they do cover.
pub(crate) fn short_phrase(methods: &BTreeSet<Method>) -> String {
    let e = expand(methods);
    let full_write = [Method::Create, Method::Update, Method::Delete]
        .iter()
        .all(|m| e.contains(m));
    let any_write =
        e.contains(&Method::Create) || e.contains(&Method::Update) || e.contains(&Method::Delete);
    let read = e.contains(&Method::Get) || e.contains(&Method::List);
    match (read, full_write, any_write) {
        (true, true, _) => "read and write".to_string(),
        (false, true, _) => "write".to_string(),
        (true, false, false) if e.contains(&Method::Get) && e.contains(&Method::List) => {
            "read".to_string()
        }
        _ => verbs(methods, "and"),
    }
}

pub(crate) fn join_words(words: &[&str], joiner: &str) -> String {
    match words {
        [] => String::new(),
        [only] => (*only).to_string(),
        [head @ .., last] => format!("{} {joiner} {last}", head.join(", ")),
    }
}

// ── paths ───────────────────────────────────────────────────────────────────────────────────

/// The Firestore root `/databases/{database}/documents/{x=**}` or the Storage root
/// `/b/{bucket}/o/{x=**}` (G8): the grant covers every document or file that has a path.
pub(crate) fn is_root(service: &Service, path: &[Segment]) -> bool {
    let (first, third) = match service {
        Service::Firestore => ("databases", "documents"),
        Service::Storage => ("b", "o"),
        Service::Other(_) => return false,
    };
    matches!(
        path,
        [
            Segment::Literal(a),
            Segment::Wildcard { recursive: false, .. },
            Segment::Literal(b),
            Segment::Wildcard { recursive: true, .. },
        ] if a == first && b == third
    )
}

/// The path without the service prefix a reader never writes (`/databases/{d}/documents` or
/// `/b/{bucket}/o`), so `/{document=**}` and `/orders/{id}` read as the client wrote them.
pub(crate) fn display_path(service: &Service, path: &[Segment]) -> String {
    render_path(relative_segments(service, path))
}

/// The path segments without the service prefix (`/databases/{d}/documents` or `/b/{bucket}/o`).
pub(crate) fn relative_segments<'p>(service: &Service, path: &'p [Segment]) -> &'p [Segment] {
    let (first, third) = match service {
        Service::Firestore => ("databases", "documents"),
        Service::Storage => ("b", "o"),
        Service::Other(_) => return path,
    };
    match path {
        [Segment::Literal(a), Segment::Wildcard { .. }, Segment::Literal(b), rest @ ..]
            if a == first && b == third =>
        {
            rest
        }
        _ => path,
    }
}

/// G5: a path word that marks public content.
pub(crate) fn is_public_word(word: &str) -> bool {
    PUBLIC_WORDS.contains(&word.to_ascii_lowercase().as_str())
}

/// Whether `name` names a collection that gives rights, however its words are joined.
pub(crate) fn is_rights_word(name: &str) -> bool {
    let plain: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    RIGHTS_WORDS.contains(&plain.as_str())
}

/// Whether the documents the path covers stand in a collection that gives rights: the last name
/// written in the path decides, so `/admins/{uid}/notes/{note}` holds notes.
fn gives_rights(path: &[Segment]) -> bool {
    path.iter()
        .rev()
        .find_map(|s| match s {
            Segment::Literal(l) => Some(is_rights_word(l)),
            _ => None,
        })
        .unwrap_or(false)
}

/// G5: the path carries a word that marks public content.
pub(crate) fn has_public_segment(path: &[Segment]) -> bool {
    path.iter().any(|s| match s {
        Segment::Literal(l) => is_public_word(l),
        _ => false,
    })
}

/// Whether `broad` covers `narrow`: every path `narrow` can match, `broad` also matches. A
/// recursive wildcard matches one or more segments in `v1` and zero or more in `v2` (G8).
///
/// A table over (segments of `broad` left, segments of `narrow` left): no recursion, and at most
/// `MAX_PATH_SEGMENTS` squared steps however many recursive wildcards `broad` has. A path longer
/// than the reader admits is not recognised as covered (the safe direction: no finding rests on it).
pub(crate) fn covers(broad: &[Segment], narrow: &[Segment], v2: bool) -> bool {
    if broad.len() > MAX_PATH_SEGMENTS || narrow.len() > MAX_PATH_SEGMENTS {
        return false;
    }
    let min = usize::from(!v2);
    let n = narrow.len();
    // `next[j]`: `broad[i + 1..]` covers `narrow[j..]`. Start at `i == broad.len()`.
    let mut next: Vec<bool> = (0..=n).map(|j| j == n).collect();
    for b in broad.iter().rev() {
        let mut cur = vec![false; n + 1];
        match b {
            Segment::Wildcard {
                recursive: true, ..
            } => {
                // Some k >= j + min with `next[k]`: a suffix-or over `next`.
                let mut any_from = vec![false; n + 2];
                for k in (0..=n).rev() {
                    any_from[k] = any_from[k + 1] || next[k];
                }
                for (j, slot) in cur.iter_mut().enumerate() {
                    *slot = j + min <= n && any_from[j + min];
                }
            }
            other => {
                for j in 0..n {
                    cur[j] = segment_covers(other, &narrow[j]) && next[j + 1];
                }
            }
        }
        next = cur;
    }
    next[0]
}

fn segment_covers(broad: &Segment, narrow: &Segment) -> bool {
    match (broad, narrow) {
        (Segment::Literal(a), Segment::Literal(b)) => a == b,
        (
            Segment::Wildcard {
                recursive: false, ..
            },
            Segment::Literal(_)
            | Segment::Wildcard {
                recursive: false, ..
            },
        ) => true,
        _ => false,
    }
}

// ── findings ────────────────────────────────────────────────────────────────────────────────

/// Build a finding: the body, then the console caveat, then (when they apply) the sentences
/// about a file that may not be the deployed one and about an unreadable `firebase.json`.
///
/// A file that may not be the deployed one ([`Located::doubts`]) never yields an asserted
/// defect: the grade drops to Review and a critical severity to high, and the reason is stated.
pub(crate) fn finding(
    rule: &'static str,
    file: &impl Located,
    line: usize,
    object: Option<String>,
    severity: &'static str,
    grade: ViolationGrade,
    body: &str,
) -> ArchViolation {
    let mut message = format!("{body} {CAVEAT}");
    for doubt in file.doubts() {
        message.push(' ');
        message.push_str(doubt.sentence());
    }
    if file.config_unreadable() {
        message.push(' ');
        message.push_str(CONFIG_UNREADABLE);
    }
    let held = !file.doubts().is_empty() && grade == ViolationGrade::Defect;
    ArchViolation {
        grade: if held { ViolationGrade::Review } else { grade },
        rule_id: rule.to_string(),
        file: file.path().to_string(),
        line,
        object,
        message,
        severity: if held && severity == crate::arch_checker::SEVERITY_CRITICAL {
            crate::arch_checker::SEVERITY_HIGH
        } else {
            severity
        },
    }
}

/// Rank of a severity for "same severity or higher" comparisons.
pub(crate) fn severity_rank(severity: &str) -> u8 {
    match severity {
        crate::arch_checker::SEVERITY_CRITICAL => 4,
        crate::arch_checker::SEVERITY_HIGH => 3,
        crate::arch_checker::SEVERITY_MEDIUM => 2,
        _ => 1,
    }
}

/// `24 November 2026`.
pub(crate) fn long_date(date: NaiveDate) -> String {
    use chrono::Datelike;
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month = MONTHS
        .get(date.month0() as usize)
        .copied()
        .unwrap_or("January");
    format!("{} {} {}", date.day(), month, date.year())
}
